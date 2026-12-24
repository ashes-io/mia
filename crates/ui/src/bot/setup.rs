use std::rc::Rc;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{
    AgentChoice, AgentId, AgentSettings, Bot, Mode, Obstacle, PermissionMode, Profile, Selection,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, TextSize as _, Tile,
    agents::Agents, button, choice, model_control, problem_note, pt, spoken, tiles,
    window::desk::Desk,
};

/// How an agent is run, for a bot or in a session of the user's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    pub agent: AgentChoice,
    /// `None` follows the mode chosen for the agent.
    pub mode: Option<Mode>,
    pub permission: PermissionMode,
}

impl Setup {
    /// What somebody new begins with. Nothing is chosen, so that the usual applies.
    fn of(agent: AgentId, settings: &AgentSettings) -> Self {
        let preferences = settings.agents.get(&agent);
        Self {
            permission: preferences.map(|it| it.permission).unwrap_or_default(),
            agent: AgentChoice {
                agent,
                selection: Selection::default(),
            },
            mode: None,
        }
    }

    pub fn apply(self, bot: &mut Bot) {
        bot.agent = self.agent;
        bot.mode = self.mode;
        bot.permission = self.permission;
    }

    /// How somebody new is run: with the user's default agent, or that of the newest bot, or else
    /// with the first one that the user has. `None` if mia knows no agent at all.
    pub fn usual(desk: &Entity<Desk>, cx: &mut App) -> Option<Self> {
        let agents = desk.read(cx).agents().clone();
        let settings = desk.read(cx).agent_settings();
        let newest = desk.read(cx).workbench().bots.last();
        let newest = newest.map(|bot| bot.agent.agent.clone());
        let agent = settings.default.clone().or(newest).or_else(|| {
            agents.update(cx, |agents, cx| {
                let all: Vec<_> = agents.profiles().iter().map(|it| it.id.clone()).collect();
                let is_missing = |agent: &&AgentId, agents: &mut Agents, cx: &mut _| {
                    matches!(agents.installation(agent, cx), Some(Err(_)))
                };
                let there = all.iter().find(|it| !is_missing(it, agents, cx));
                there.or(all.first()).cloned()
            })
        })?;
        Some(Self::of(agent, &settings))
    }

    /// The same with another agent, as far as that one can do it. What was as usual before is as
    /// usual for that one.
    fn with_agent(&self, profile: &Profile, settings: &AgentSettings) -> Self {
        let has = |mode: &Mode| profile.capabilities(*mode).is_some();
        let before = Self::of(self.agent.agent.clone(), settings);
        let mut setup = Self::of(profile.id.clone(), settings);
        setup.mode = self.mode.filter(has);
        if self.permission != before.permission {
            setup.permission = self.permission;
        }
        setup.fitted(profile, settings.mode(&profile.id))
    }

    fn with_mode(&self, mode: Option<Mode>, profile: &Profile, usual: Mode) -> Self {
        let setup = Self {
            mode,
            ..self.clone()
        };
        setup.fitted(profile, usual)
    }

    /// Falls back on a permission mode that the agent has.
    fn fitted(self, profile: &Profile, usual: Mode) -> Self {
        let known = permissions(profile, self.mode, usual);
        let permission = match known.first() {
            Some(first) if !known.contains(&self.permission) => *first,
            _ => self.permission,
        };
        Self { permission, ..self }
    }
}

impl From<&Bot> for Setup {
    fn from(bot: &Bot) -> Self {
        Self {
            agent: bot.agent.clone(),
            mode: bot.mode,
            permission: bot.permission,
        }
    }
}

fn permissions(profile: &Profile, mode: Option<Mode>, usual: Mode) -> &[PermissionMode] {
    let mode = profile.mode(mode, usual);
    let capabilities = mode.and_then(|mode| profile.capabilities(mode));
    capabilities.map_or(&[], |it| &it.permissions)
}

/// Is told how the user wants a setup to be.
type OnChange = Rc<dyn Fn(Setup, &mut Window, &mut App)>;

/// The lines of a [`form`](crate::form) that change a setup. `on_change` gets it as the user wants
/// it. Tiles stand side by side, or one below the other where the form is `narrow`.
pub fn setup_lines(
    desk: &Entity<Desk>,
    setup: &Setup,
    narrow: bool,
    on_change: impl Fn(Setup, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Vec<FormLine> {
    let on_change: OnChange = Rc::new(on_change);
    let settings = desk.read(cx).agent_settings();
    let agents = desk.read(cx).agents().clone();
    let profiles = agents.read(cx).profiles().to_vec();
    let agent = agent_control(
        desk,
        setup,
        &profiles,
        columns(profiles.len(), narrow),
        on_change.clone(),
        cx,
    );
    let chosen = profiles
        .iter()
        .find(|profile| profile.id == setup.agent.agent);
    let Some(profile) = chosen.cloned() else {
        return vec![FormLine::new("Agent", agent)];
    };
    let below = below_agent(
        "model",
        desk,
        setup,
        &profile,
        on_change.clone(),
        window,
        cx,
    );
    let mut lines = vec![FormLine::new("Agent", agent).note(Some(below))];
    let usual = settings.mode(&profile.id);
    lines.extend(way_lines(setup, &profile, usual, narrow, on_change, cx));
    lines
}

/// As many tiles side by side as there is room for.
fn columns(count: usize, narrow: bool) -> u16 {
    match count {
        _ if narrow => 1,
        4 => 2,
        count => count.clamp(1, 3) as u16,
    }
}

/// The lines about the way the agent works: how it is shown, and what it may do. Without a choice,
/// it is shown in the `usual` mode.
pub fn way_lines(
    setup: &Setup,
    profile: &Profile,
    usual: Mode,
    narrow: bool,
    on_change: OnChange,
    cx: &App,
) -> Vec<FormLine> {
    let l = cx.language();
    let mut lines = Vec::new();
    let modes = [Mode::Chat, Mode::Terminal];
    let offered: Vec<_> = modes
        .into_iter()
        .filter(|mode| profile.capabilities(*mode).is_some())
        .collect();
    if offered.len() > 1 {
        let usual_name = l.usual(profile.mode(None, usual).unwrap_or_default());
        let names = std::iter::once(usual_name)
            .chain(offered.iter().map(|mode| l.mode(*mode).into()))
            .collect::<Vec<SharedString>>();
        let wanted: Vec<_> = std::iter::once(None)
            .chain(offered.into_iter().map(Some))
            .collect();
        let chosen = wanted.iter().position(|mode| *mode == setup.mode);
        let control = {
            let (setup, profile, on_change) = (setup.clone(), profile.clone(), on_change.clone());
            choice(
                "mode",
                names,
                chosen.unwrap_or_default(),
                move |nth, window, cx| {
                    on_change(setup.with_mode(wanted[nth], &profile, usual), window, cx);
                },
                cx,
            )
            .aria_label(l.pick("Shown as", "显示方式"))
        };
        let hint = l.pick(
            "Chat is mia's own view, Terminal the agent's own interface.",
            "聊天是 mia 自己的界面，终端是 agent 自带的界面。",
        );
        lines.push(FormLine::new(l.pick("Shown as", "显示方式"), control).hint(hint));
    }

    let name = l.pick("What it may do", "它能做什么");
    let permissions = permissions(profile, setup.mode, usual).to_vec();
    if permissions.is_empty() {
        let words = l.pick("Only the agent itself decides that.", "由 agent 自己决定。");
        lines.push(FormLine::new(
            name,
            spoken(words).text_color(cx.palette().soft),
        ));
        return lines;
    }
    let chosen = permissions.iter().position(|it| *it == setup.permission);
    let explained: Vec<_> = permissions
        .iter()
        .map(|permission| Tile {
            picture: None,
            title: l.permission(*permission).into(),
            detail: l.what_it_allows(*permission).into(),
        })
        .collect();
    let control = {
        let (columns, setup) = (columns(explained.len(), narrow), setup.clone());
        tiles(
            "permission",
            name,
            explained,
            chosen,
            columns,
            move |nth, window, cx| {
                let setup = Setup {
                    permission: permissions[nth],
                    ..setup.clone()
                };
                on_change(setup, window, cx);
            },
            cx,
        )
    };
    lines.push(FormLine::new(name, control));
    lines
}

fn agent_control(
    desk: &Entity<Desk>,
    setup: &Setup,
    profiles: &[Profile],
    columns: u16,
    on_change: OnChange,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let settings = desk.read(cx).agent_settings();
    let agents = desk.read(cx).agents().clone();
    let shown: Vec<_> = agents.update(cx, |agents, cx| {
        let tile = |profile: &Profile| Tile {
            picture: None,
            title: profile.name.clone().into(),
            detail: match agents.installation(&profile.id, cx) {
                None => l.pick("Looking for it…", "正在找…").into(),
                Some(Ok(installation)) => match installation.version {
                    Some(version) => version.to_string().into(),
                    None => l.pick("Installed", "已安装").into(),
                },
                Some(Err(obstacle)) => l.short_obstacle(obstacle).into(),
            },
        };
        profiles.iter().map(tile).collect()
    });
    let chosen = profiles
        .iter()
        .position(|profile| profile.id == setup.agent.agent);
    let (setup, profiles) = (setup.clone(), profiles.to_vec());
    tiles(
        "agent",
        "Agent",
        shown,
        chosen,
        columns,
        move |nth, window, cx| {
            on_change(setup.with_agent(&profiles[nth], &settings), window, cx);
        },
        cx,
    )
}

/// The model of the chosen agent with its options, or what keeps the user from choosing one.
pub fn below_agent(
    id: impl Into<ElementId>,
    desk: &Entity<Desk>,
    setup: &Setup,
    profile: &Profile,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let agents = desk.read(cx).agents().clone();
    let found = agents.update(cx, |agents, cx| {
        agents.installation(&profile.id, cx).cloned()
    });
    match found {
        Some(Err(obstacle)) => obstacle_note(profile, &obstacle, &agents, cx).into_any_element(),
        _ => model_part(id, desk, setup, profile, on_change, window, cx),
    }
}

/// Has mia find out about all agents anew.
pub fn look_again(name: &'static str, agents: &Entity<Agents>) -> impl IntoElement + use<> {
    let agents = agents.clone();
    button("look-again", name)
        .on_click(move |_, _, cx| agents.update(cx, |agents, cx| agents.look_again(cx)))
}

/// Why an agent cannot be used, and what the user can do about it.
pub fn obstacle_note(
    profile: &Profile,
    obstacle: &Obstacle,
    agents: &Entity<Agents>,
    cx: &App,
) -> Div {
    let l = cx.language();
    let words = match obstacle {
        Obstacle::NotInstalled(_) if profile.guide.is_some() => l.install_it(&profile.name).into(),
        Obstacle::NotInstalled(program) => l.no_such_program(program),
        obstacle => l.obstacle(obstacle),
    };
    let guide = profile.guide.clone().map(|guide| {
        button("guide", l.pick("How to install it", "怎么安装"))
            .on_click(move |_, _, cx| cx.open_url(&guide))
    });
    div()
        .v_flex()
        .items_start()
        .gap(pt(6.))
        .child(spoken(words).list().text_color(cx.palette().soft))
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap(pt(6.))
                .children(guide)
                .child(look_again(l.pick("Look again", "再找一次"), agents)),
        )
}

/// The control for the model of an agent that the user has, once it has said which there are.
pub fn model_part(
    id: impl Into<ElementId>,
    desk: &Entity<Desk>,
    setup: &Setup,
    profile: &Profile,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let l = cx.language();
    let p = cx.palette();
    let agents = desk.read(cx).agents().clone();
    let models = agents.update(cx, |agents, cx| agents.models(&profile.id, cx).cloned());
    match models {
        Some(Ok(models)) if models.is_empty() => div().into_any_element(),
        Some(Ok(models)) => {
            let selection = setup.agent.selection.clone();
            let setup = setup.clone();
            let control = model_control(
                id.into(),
                &models,
                &selection,
                move |selection, window, cx| {
                    let mut setup = setup.clone();
                    setup.agent.selection = selection;
                    on_change(setup, window, cx);
                },
                window,
                cx,
            );
            div().w_full().pt(pt(4.)).child(control).into_any_element()
        }
        Some(Err(refused)) => div()
            .v_flex()
            .items_start()
            .gap(pt(6.))
            .child(problem_note(l.no_models(&refused), cx))
            .child(look_again(l.pick("Try again", "再试一次"), &agents))
            .into_any_element(),
        None => spoken(l.asking_for_models(&profile.name))
            .list()
            .text_color(p.faint)
            .into_any_element(),
    }
}

impl Language {
    fn usual(self, mode: Mode) -> SharedString {
        match self {
            Self::English => format!("Default ({})", self.mode(mode)),
            Self::Chinese => format!("默认（{}）", self.mode(mode)),
        }
        .into()
    }

    fn short_obstacle(self, obstacle: &Obstacle) -> &'static str {
        match obstacle {
            Obstacle::NotInstalled(_) => self.pick("Not installed", "没有安装"),
            Obstacle::TooOld { .. } => self.pick("Too old", "版本太旧"),
            _ => self.pick("Does not run", "运行不了"),
        }
    }

    fn no_such_program(self, program: &str) -> SharedString {
        match self {
            Self::English => format!("There is no program {program} that mia could start."),
            Self::Chinese => format!("找不到能启动的程序 {program}。"),
        }
        .into()
    }

    fn install_it(self, agent: &str) -> String {
        match self {
            Self::English => format!(
                "{agent} is not installed. Install it and sign in there once; until then nothing \
                 can start with it."
            ),
            Self::Chinese => {
                format!("没有安装 {agent}。请先装好并在里面登录一次，在那之前什么都启动不了。")
            }
        }
    }

    fn asking_for_models(self, agent: &str) -> SharedString {
        match self {
            Self::English => format!("Asking {agent} for its models…"),
            Self::Chinese => format!("正在问 {agent} 有哪些模型…"),
        }
        .into()
    }
}
