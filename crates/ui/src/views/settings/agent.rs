//! One agent: whether it is there, what is usual for it, and how its program is started.

use std::rc::Rc;

use gpui_kit::{
    component::{Disableable as _, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{
    AgentChoice, AgentId, AgentPreferences, AgentSettings, CustomAgent, Installation, ModelSpec,
    Obstacle, Profile, Refused, Setup, Variable,
};

use super::{
    agents, ask_once,
    command::CommandForm,
    environment::Environment,
    live_line,
    page::{group, page},
    well,
    words::Problem,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, LiveText, Measures as _, TextSize as _,
    bot::{look_again, model_part, obstacle_note, way_lines},
    button, form, height, hint, problem_note, pt, spoken,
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
    let field = LiveText::new(path.unwrap_or_default(), "", use_path, window, cx);
    let input = field.read(cx).input().clone();
    hint(&input, |l| l.found_by_its_name(), window, cx);
    field
}

struct AgentPage {
    desk: Entity<Desk>,
    agent: AgentId,
    start: Start,
    environment: Entity<Environment>,
    leaving: Option<Task<()>>,
    /// Why the agent could not be removed.
    kept_back: Option<Refused>,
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
        let (page, name) = (cx.entity(), name.to_owned());
        ask_once(
            move |l| {
                (
                    l.remove_from_mia(&name),
                    l.it_is_still_in_use(),
                    l.remove_this(&name),
                )
            },
            move |_, cx| page.update(cx, Self::remove),
            window,
            cx,
        );
    }

    /// Removes an agent that the user has added, with its secrets. It stays if they do.
    fn remove(&mut self, cx: &mut Context<Self>) {
        let environment = agents::preferences(&self.desk, &self.agent, cx).environment;
        let names: Vec<_> = environment
            .into_iter()
            .filter(|(_, variable)| *variable == Variable::Secret)
            .map(|(name, _)| name)
            .collect();
        let host = self.desk.read(cx).host().clone();
        let agent = self.agent.clone();
        self.kept_back = None;
        self.leaving = Some(cx.spawn(async move |page, cx| {
            let mut failed = None;
            for name in names {
                let deleted = cx
                    .update(|cx| host.delete_variable(&agent, &name, cx))
                    .await;
                if let Err(error) = deleted {
                    failed = Some(error);
                    break;
                }
            }
            page.update(cx, |page, cx| {
                page.leaving = None;
                match failed {
                    Some(error) => page.kept_back = Some(error),
                    None => page.forget(cx),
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
        let again = look_again(l.look_again(), agents);
        let words = match found {
            None => l.looking_for_it().into(),
            Some(_) => l.whereabouts(profile, found),
        };
        let line = div().h_flex().flex_wrap().gap(pt(8.)).min_h(height::SMALL);
        let wait = |words: SharedString| spoken(words).list().text_color(cx.palette().soft);
        // Only its answer shows that a program which mia does not know is an agent.
        let has_to_answer = matches!(self.start, Start::Command(_)) && profile.chat.is_some();
        match (found, models) {
            (None, _) => line.child(wait(words)),
            (Some(Err(obstacle)), _) => obstacle_note(profile, obstacle, &self.desk, cx),
            (Some(Ok(_)), None) if has_to_answer => {
                line.child(wait(l.waiting_for_its_answer().into()))
            }
            (Some(Ok(_)), Some(Err(refused))) if has_to_answer => {
                let reason = l.gives_no_answer(&l.refused(refused));
                line.child(problem_note(reason, cx)).child(again)
            }
            (Some(Ok(_)), _) if has_to_answer => {
                let answers = l.it_answers();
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
            FormLine::new(l.model_and_options(), div().w_full().child(control))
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
        let nothing_there = (is_missing && is_chosen).then(|| l.no_program_at_this_path());
        let line = live_line(l.path(), path, l, cx)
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
            button("remove", l.remove_named(&name))
                .disabled(self.leaving.is_some())
                .on_click(cx.listener(move |page, _, window, cx| {
                    page.ask_to_remove(&name, window, cx);
                }))
        });
        let kept_back = (self.kept_back.as_ref()).map(|error| {
            let reason = match error {
                Refused::Keyring(error) => error.0.clone(),
                other => l.refused(other),
            };
            problem_note(l.stays_for_its_secrets(&reason), cx).into_any_element()
        });
        let state = self.state(&profile, found.as_ref(), models.as_ref(), cx);
        let usual = group(
            l.usual_choices(),
            self.usual(&profile, has_models, window, cx),
        )
        .about(l.what_new_sessions_begin_with());
        let environment =
            group(l.environment(), self.environment.clone()).about(l.what_the_agent_gets_besides());
        page(profile.name.clone(), l.how_this_agent_is_run())
            .back(Spot::Agents, l.agents(), &self.desk, cx)
            .actions(remove)
            .above(kept_back)
            .above([state])
            .left([usual])
            .right([group(l.program(), start), environment])
            .into_any_element()
    }
}
