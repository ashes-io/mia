//! One agent: whether it is there, what is usual for it, and how its program is started.

use std::rc::Rc;

use gpui_kit::{
    component::{Disableable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{
    AgentChoice, AgentId, AgentPreferences, AgentSettings, CustomAgent, Installation, ModelSpec,
    Obstacle, Profile, Refused, Variable,
};
use mia_keyring::{KeyringError, Secret};

use super::{
    agents, ask_once, command::CommandForm, environment::Environment, head, live_line, way_back,
    well, words::Problem,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, Measures as _,
    TextSize as _,
    bot::{Setup, look_again, model_part, obstacle_note, way_lines},
    button, form, form_name, height, problem_note, pt, spoken,
    thread::on_a_thread,
    window::{
        MEDIUM,
        desk::{Desk, Spot},
        words::joined,
    },
};

pub fn open(agent: AgentId, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let settings = desk.read(cx).agent_settings();
    let custom = settings.custom.into_iter().find(|it| it.id == agent);
    let start = match custom {
        Some(custom) => Start::Command(command(custom, desk, window, cx)),
        None => Start::Program(program(&agent, desk, window, cx)),
    };
    let environment = Environment::new(agent.clone(), desk, window, cx);
    let known = desk.read(cx).agents().clone();
    cx.new(|cx| {
        if let Start::Program(path) = &start {
            cx.observe(path, |_, _, cx| cx.notify()).detach();
        }
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&known, |_, _, cx| cx.notify()).detach();
        AgentPage {
            desk: desk.clone(),
            agent,
            start,
            environment,
            leaving: None,
            kept_back: None,
        }
    })
    .into()
}

/// Has the user change the command of an agent that they have added.
fn command(
    agent: CustomAgent,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<CommandForm> {
    let keep = {
        let desk = desk.clone();
        move |agent: &CustomAgent, cx: &mut App| {
            let replace = |settings: &mut AgentSettings| {
                let mut all = settings.custom.iter_mut();
                if let Some(it) = all.find(|it| it.id == agent.id) {
                    it.clone_from(agent);
                }
            };
            agents::change(&desk, replace, cx);
        }
    };
    CommandForm::new(agent, desk, keep, window, cx)
}

/// Has the user say where the program of an agent is.
fn program(
    agent: &AgentId,
    desk: &Entity<Desk>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<LiveText<Problem>> {
    let path = agents::preferences(desk, agent, cx).program;
    let path = path.map(|path| path.display().to_string());
    let use_path = {
        let (desk, agent) = (desk.clone(), agent.clone());
        move |path: &str, cx: &mut App| {
            if !path.is_empty() && !path.starts_with('/') {
                return Err(Problem::NoFullPath);
            }
            let path = (!path.is_empty()).then(|| path.into());
            agents::change_one(&desk, &agent, |it| it.program = path, cx);
            Ok(())
        }
    };
    let looked_up = cx.language().pick("Found by its name", "按名字查找");
    LiveText::new(path.unwrap_or_default(), looked_up, use_path, window, cx)
}

struct AgentPage {
    desk: Entity<Desk>,
    agent: AgentId,
    start: Start,
    environment: Entity<Environment>,
    leaving: Option<Task<()>>,
    /// Why the agent could not be removed.
    kept_back: Option<KeyringError>,
}

/// What the user can say about how an agent is started.
enum Start {
    /// mia knows all but the path to its program.
    Program(Entity<LiveText<Problem>>),
    /// The user has added it, so mia knows nothing.
    Command(Entity<CommandForm>),
}

impl AgentPage {
    fn ask_to_remove(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.language();
        let page = cx.entity();
        ask_once(
            l.remove_question(name),
            l.pick(
                "Bots and sessions that use it cannot start until they get another agent.",
                "用它的 bot 和会话要先换一个 agent，才能再启动。",
            ),
            l.remove(name),
            move |_, cx| page.update(cx, Self::remove),
            window,
            cx,
        );
    }

    /// Removes an agent that the user has added, with its secrets. It stays if they do.
    fn remove(&mut self, cx: &mut Context<Self>) {
        let environment = agents::preferences(&self.desk, &self.agent, cx).environment;
        let secrets: Vec<_> = environment
            .into_iter()
            .filter(|(_, variable)| *variable == Variable::Secret)
            .map(|(name, _)| Secret::variable(&self.agent, &name))
            .collect();
        self.kept_back = None;
        self.leaving = Some(cx.spawn(async move |page, cx| {
            let deleted = on_a_thread(move || secrets.iter().try_for_each(Secret::delete)).await;
            page.update(cx, |page, cx| {
                page.leaving = None;
                match deleted {
                    Some(Err(error)) => page.kept_back = Some(error),
                    _ => page.forget(cx),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn forget(&self, cx: &mut App) {
        let forget = |settings: &mut AgentSettings| {
            settings.custom.retain(|it| it.id != self.agent);
            settings.agents.remove(&self.agent);
            settings.default.take_if(|it| *it == self.agent);
        };
        agents::change(&self.desk, forget, cx);
        self.desk
            .update(cx, |desk, cx| desk.open_settings(Spot::Agents, cx));
    }

    /// Where it is, or what to do if it cannot be used.
    fn state(
        &self,
        profile: &Profile,
        found: Option<&Result<Installation, Obstacle>>,
        models: Option<&Result<Vec<ModelSpec>, Refused>>,
        cx: &App,
    ) -> Div {
        let l = cx.language();
        let agents = self.desk.read(cx).agents();
        let again = look_again(l.pick("Look again", "再找一次"), agents);
        let words = l.whereabouts(found);
        let line = div().h_flex().flex_wrap().gap(pt(8.)).min_h(height::SMALL);
        let wait = |words: SharedString| spoken(words).list().text_color(cx.palette().soft);
        // Only its answer shows that a program which mia does not know is an agent.
        let has_to_answer = matches!(self.start, Start::Command(_)) && profile.chat.is_some();
        match (found, models) {
            (None, _) => line.child(wait(words)),
            (Some(Err(obstacle)), _) => obstacle_note(profile, obstacle, agents, cx),
            (Some(Ok(_)), None) if has_to_answer => line.child(wait(
                l.pick("Waiting for its answer…", "正在等它回应…").into(),
            )),
            (Some(Ok(_)), Some(Err(refused))) if has_to_answer => {
                let reason = l.gives_no_answer(&l.refused(refused));
                line.child(problem_note(reason, cx)).child(again)
            }
            (Some(Ok(_)), _) if has_to_answer => {
                let answers = l.pick("It answers", "它有回应");
                line.child(well(joined([answers, &*words]), cx))
                    .child(again)
            }
            (Some(Ok(_)), _) => line.child(well(words, cx)).child(again),
        }
    }

    /// What applies to its bots and sessions unless something else is chosen there.
    fn usual(
        &self,
        profile: &Profile,
        has_models: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = cx.language();
        let preferences = agents::preferences(&self.desk, &self.agent, cx);
        let setup = Setup {
            agent: AgentChoice {
                agent: self.agent.clone(),
                selection: preferences.selection,
            },
            mode: preferences.mode,
            permission: preferences.permission,
        };
        let set = {
            let (desk, agent) = (self.desk.clone(), self.agent.clone());
            move |setup: Setup, _: &mut Window, cx: &mut App| {
                let set = |preferences: &mut AgentPreferences| {
                    preferences.selection = setup.agent.selection;
                    preferences.mode = setup.mode;
                    preferences.permission = setup.permission;
                };
                agents::change_one(&desk, &agent, set, cx);
            }
        };
        let set = Rc::new(set);
        let model = has_models.then(|| {
            let set = set.clone();
            let control = model_part("model", &self.desk, &setup, profile, set, window, cx);
            FormLine::new(
                l.pick("Model and options", "模型和选项"),
                div().w_full().child(control),
            )
        });
        let usual = self.desk.read(cx).agent_settings().mode;
        let narrow = cx.points(window.viewport_size().width) < MEDIUM;
        let way = way_lines(&setup, profile, usual, narrow, set, cx);
        form(model.into_iter().chain(way), cx)
    }

    /// Where its program is.
    fn path(
        &self,
        path: &Entity<LiveText<Problem>>,
        profile: &Profile,
        is_missing: bool,
        cx: &App,
    ) -> Div {
        let l = cx.language();
        let is_chosen = agents::preferences(&self.desk, &self.agent, cx)
            .program
            .is_some();
        let nothing_there = (is_missing && is_chosen)
            .then(|| l.pick("There is no program at this path.", "这个路径上没有程序。"));
        let line = live_line(l.pick("Path", "路径"), path, l, cx)
            .hint(l.where_it_is_looked_up(&profile.program))
            .or_problem(nothing_there);
        form([line], cx)
    }
}

impl Render for AgentPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let agents = self.desk.read(cx).agents().clone();
        let Some(profile) = agents.read(cx).profile(&self.agent).cloned() else {
            return div().into_any_element();
        };
        let (found, models) = agents.update(cx, |agents, cx| {
            let found = agents.installation(&profile.id, cx).cloned();
            let is_there = matches!(found, Some(Ok(_)));
            let models = is_there.then(|| agents.models(&profile.id, cx).cloned());
            (found, models.flatten())
        });
        let has_models = match (&self.start, &models) {
            (_, Some(Ok(models))) => !models.is_empty(),
            // What keeps it from answering is said above.
            (Start::Command(_), _) => false,
            (Start::Program(_), _) => matches!(found, Some(Ok(_))),
        };
        let start = match &self.start {
            Start::Command(command) => command.clone().into_any_element(),
            Start::Program(path) => {
                let is_missing = matches!(found, Some(Err(Obstacle::NotInstalled(_))));
                self.path(path, &profile, is_missing, cx).into_any_element()
            }
        };
        let remove = matches!(self.start, Start::Command(_)).then(|| {
            let name = profile.name.clone();
            let remove = button("remove", l.remove_named(&name))
                .disabled(self.leaving.is_some())
                .on_click(cx.listener(move |page, _, window, cx| {
                    page.ask_to_remove(&name, window, cx);
                }));
            div().flex().pt(pt(8.)).child(remove)
        });
        let kept_back = self.kept_back.as_ref();
        div()
            .v_flex()
            .gap(pt(12.))
            .child(way_back(
                Spot::Agents,
                l.pick("Agents", "Agent"),
                &self.desk,
                cx,
            ))
            .child(head(
                profile.name.clone(),
                l.pick(
                    "How mia runs this agent on your machine.",
                    "mia 在这台机器上怎样运行它。",
                ),
                cx,
            ))
            .child(self.state(&profile, found.as_ref(), models.as_ref(), cx))
            .child(form_name(
                l.pick("Usual choices", "平常的选择"),
                Some(l.pick(
                    "New bots and sessions begin with these. A bot without a model or view of its \
                     own follows each change here.",
                    "新的 bot 和会话从这些开始。没有单独选模型和显示方式的 bot，会跟着这里变。",
                )),
                cx,
            ))
            .child(self.usual(&profile, has_models, window, cx))
            .child(form_name(l.pick("Program", "程序"), None, cx))
            .child(start)
            .child(form_name(
                l.pick("Environment", "环境变量"),
                Some(l.pick(
                    "The agent gets these beside what mia itself was started with.",
                    "除了 mia 启动时的环境变量，agent 还会得到这些。",
                )),
                cx,
            ))
            .child(self.environment.clone())
            .children(remove)
            .children(kept_back.map(|error| problem_note(l.stays_for_its_secrets(error), cx)))
            .into_any_element()
    }
}

impl Language {
    fn gives_no_answer(self, reason: &str) -> String {
        match self {
            Self::English => format!("It does not answer as an ACP agent does: {reason}"),
            Self::Chinese => format!("它没有像 ACP agent 那样回应：{reason}"),
        }
    }

    fn stays_for_its_secrets(self, error: &KeyringError) -> String {
        match self {
            Self::English => {
                format!("It is still here, because its secrets are still in the keyring: {error}")
            }
            Self::Chinese => format!("它的机密还留在密钥环里，所以没有删除：{error}"),
        }
    }

    fn where_it_is_looked_up(self, program: &str) -> SharedString {
        match self {
            Self::English => format!("Without one, mia looks for {program} in your PATH."),
            Self::Chinese => format!("不填时，mia 在 PATH 里找 {program}。"),
        }
        .into()
    }
}
