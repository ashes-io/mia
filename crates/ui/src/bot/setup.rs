use std::rc::Rc;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{AgentChoice, AgentId, Bot, Mode, Obstacle, PermissionMode, Profile, Selection};

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, TextSize as _, Tile,
    agents::Agents, button, choice, model_control, problem_note, spoken, tiles, window::desk::Desk,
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
    /// The most careful way to run an agent.
    pub fn of(agent: AgentId) -> Self {
        Self {
            agent: AgentChoice {
                agent,
                selection: Selection::default(),
            },
            mode: None,
            permission: PermissionMode::Ask,
        }
    }

    pub fn apply(self, bot: &mut Bot) {
        bot.agent = self.agent;
        bot.mode = self.mode;
        bot.permission = self.permission;
    }

    /// How somebody new is run: with the agent of the newest bot, or else with the first one that
    /// the user has. `None` if mia knows no agent at all.
    pub fn usual(desk: &Entity<Desk>, cx: &mut App) -> Option<Self> {
        let agents = desk.read(cx).agents().clone();
        let newest = desk.read(cx).workbench().bots.last();
        let newest = newest.map(|bot| bot.agent.agent.clone());
        let agent = newest.or_else(|| {
            agents.update(cx, |agents, cx| {
                let all: Vec<_> = agents.profiles().iter().map(|it| it.id.clone()).collect();
                let is_missing = |agent: &&AgentId, agents: &mut Agents, cx: &mut _| {
                    matches!(agents.installation(agent, cx), Some(Err(_)))
                };
                let there = all.iter().find(|it| !is_missing(it, agents, cx));
                there.or(all.first()).cloned()
            })
        })?;
        Some(Self::of(agent))
    }

    /// The same with another agent, as far as that one can do it.
    fn with_agent(&self, profile: &Profile, usual: Mode) -> Self {
        let has = |mode: &Mode| profile.capabilities(*mode).is_some();
        let setup = Self {
            mode: self.mode.filter(has),
            permission: self.permission,
            ..Self::of(profile.id.clone())
        };
        setup.fitted(profile, usual)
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
    let l = cx.language();
    let on_change: OnChange = Rc::new(on_change);
    let settings = desk.read(cx).agent_settings();
    let agents = desk.read(cx).agents().clone();
    let profiles = agents.read(cx).profiles().to_vec();
    let columns = |count: usize| match count {
        _ if narrow => 1,
        4 => 2,
        count => count.clamp(1, 3) as u16,
    };

    let agent = agent_control(
        desk,
        setup,
        &profiles,
        columns(profiles.len()),
        on_change.clone(),
        cx,
    );
    let chosen = profiles
        .iter()
        .find(|profile| profile.id == setup.agent.agent);
    let Some(profile) = chosen.cloned() else {
        return vec![FormLine::new("Agent", agent)];
    };
    let below = below_agent(desk, setup, &profile, on_change.clone(), window, cx);
    let mut lines = vec![FormLine::new("Agent", agent).note(Some(below))];
    let usual = settings.mode(&profile.id);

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
    let permissions = permissions(&profile, setup.mode, usual).to_vec();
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
        let (columns, setup) = (columns(explained.len()), setup.clone());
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
            let usual = settings.mode(&profiles[nth].id);
            on_change(setup.with_agent(&profiles[nth], usual), window, cx);
        },
        cx,
    )
}

/// The model of the chosen agent with its options, or what keeps the user from choosing one.
fn below_agent(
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
    let look_again = |name: &'static str| {
        let agents = agents.clone();
        button("look-again", name)
            .on_click(move |_, _, cx| agents.update(cx, |agents, cx| agents.look_again(cx)))
    };
    let found = agents.update(cx, |agents, cx| {
        agents.installation(&profile.id, cx).cloned()
    });
    if let Some(Err(obstacle)) = found {
        let words = match &obstacle {
            Obstacle::NotInstalled(_) => l.install_it(&profile.name).into(),
            obstacle => l.obstacle(obstacle),
        };
        let guide = profile.guide.clone();
        return div()
            .v_flex()
            .items_start()
            .gap(px(8.))
            .child(spoken(words).list().text_color(p.soft))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(guide.map(|guide| {
                        button("guide", l.pick("How to install it", "怎么安装"))
                            .on_click(move |_, _, cx| cx.open_url(&guide))
                    }))
                    .child(look_again(l.pick("Look again", "再找一次"))),
            )
            .into_any_element();
    }
    let models = agents.update(cx, |agents, cx| agents.models(&profile.id, cx).cloned());
    match models {
        Some(Ok(models)) => {
            let selection = setup.agent.selection.clone();
            let setup = setup.clone();
            let control = model_control(
                "model",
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
            div().w_full().pt(px(4.)).child(control).into_any_element()
        }
        Some(Err(refused)) => div()
            .v_flex()
            .items_start()
            .gap(px(8.))
            .child(problem_note(l.no_models(&l.refused(&refused)), cx))
            .child(look_again(l.pick("Try again", "再试一次")))
            .into_any_element(),
        None => spoken(l.asking_for_models(&profile.name))
            .list()
            .text_color(p.faint)
            .into_any_element(),
    }
}

impl Language {
    pub fn mode(self, mode: Mode) -> &'static str {
        match mode {
            Mode::Chat => self.pick("Chat", "聊天"),
            Mode::Terminal => self.pick("Terminal", "终端"),
        }
    }

    fn usual(self, mode: Mode) -> SharedString {
        match self {
            Self::English => format!("Default ({})", self.mode(mode)),
            Self::Chinese => format!("默认（{}）", self.mode(mode)),
        }
        .into()
    }

    fn what_it_allows(self, permission: PermissionMode) -> &'static str {
        match permission {
            PermissionMode::Ask => self.pick(
                "Before it changes a file or runs a command",
                "改文件、运行命令之前都先问你",
            ),
            PermissionMode::AcceptEdits => {
                self.pick("Asks only before it runs a command", "运行命令之前才问你")
            }
            PermissionMode::FullAccess => self.pick(
                "Never asks, and can do all that you can",
                "什么都不问，你能做的它都能做",
            ),
        }
    }

    fn short_obstacle(self, obstacle: &Obstacle) -> &'static str {
        match obstacle {
            Obstacle::NotInstalled(_) => self.pick("Not installed", "没有安装"),
            Obstacle::TooOld { .. } => self.pick("Too old", "版本太旧"),
            _ => self.pick("Does not run", "运行不了"),
        }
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

    fn no_models(self, reason: &str) -> String {
        match self {
            Self::English => format!("It did not say which models it has: {reason}"),
            Self::Chinese => format!("它没有说有哪些模型：{reason}"),
        }
    }
}
