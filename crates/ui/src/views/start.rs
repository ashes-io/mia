//! What the user finds while nothing is open: choose a project, how the task is worked on, who
//! does it and what they may do, write what to build, and press Enter — Mia starts an isolated task session and spawns the lead
//! and specialists from role templates automatically.

use std::{path::PathBuf, rc::Rc};

use gpui_kit::{
    component::{
        Disableable as _, IndexPath, StyledExt as _, WindowExt as _,
        button::ButtonVariants as _,
        input::{InputEvent, InputState},
        popover::Popover,
        select::{SelectEvent, SelectState},
    },
    prelude::*,
    *,
};
use mia_domain::{
    AgentChoice, Animal, BuiltIn, Capabilities, Character, ConnectError, Person, Project,
    ProjectCommand, ProjectId, Selection, SessionId, Setup, WishedMission, Words,
};
use uuid::Uuid;

use super::new_session::project_hurdle;
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, Language, Measures as _, Named,
    STRONG, Surfaces as _, TextSize as _,
    album::Thing,
    bot::{
        OnChange, agent_hurdle, agent_menu, effective_enabled_templates, template_settings,
        usual_setup,
    },
    bust, choice, circle,
    conversation::project_room_mention_candidates,
    form, heading, icon_button, main_button, main_icon_button,
    mission::task_mode_choice,
    pt, radius, select,
    service_files::{self, PathTarget},
    setup::{Room, agent_chip, permission_choice, words_of},
    small_button, spoken, text_field,
    window::desk::{Desk, Spot},
    words_field::{WordsField, Wrote},
};

/// How many lines the field shows before it scrolls.
const LINES: usize = 8;

/// The template of whoever takes on a task that names nobody.
const LEAD: &str = "tech-lead";

/// Built-in specialist chips previewed quietly below the start field, in representative order.
const PREVIEW_ROLES: &[&str] = &[
    "tech-lead",
    "architect",
    "researcher",
    "frontend-engineer",
    "backend-engineer",
    "reviewer",
];

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Start::new(desk, window, cx)).into()
}

struct Start {
    desk: Entity<Desk>,
    /// The last entry stands for a project that is not there yet.
    projects: Entity<SelectState<Vec<Named<Option<ProjectId>>>>>,
    known_projects: Vec<(ProjectId, SharedString)>,
    shown_project: Option<ProjectId>,
    /// The folder of a project that the user has just added, until it is there.
    awaited_project: Option<PathBuf>,
    words: Entity<WordsField>,
    wish: Option<WishedMission>,
    /// How the bot is run. `None` while the user has chosen nothing.
    setup: Option<Setup>,
    is_sending: bool,
    /// On a brand-new install, whether the user chose to connect to another computer instead.
    connects_elsewhere: bool,
    device_name: Entity<InputState>,
    pairing_code: Entity<InputState>,
    connecting: bool,
    connect_problem: Option<ConnectError>,
    was_showing: bool,
    seen_revision: u64,
    _connecting_task: Option<Task<()>>,
}

impl Start {
    fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let projects = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        cx.subscribe_in(
            &projects,
            window,
            |this: &mut Self, _, event, window, cx| match event {
                SelectEvent::Confirm(Some(None)) => {
                    this.show_project(window, cx);
                    this.add_project(window, cx);
                }
                SelectEvent::Confirm(project) => {
                    this.shown_project = project.flatten();
                    let project = this.shown_project;
                    this.desk
                        .update(cx, |desk, cx| desk.select_start_project(project, cx));
                    cx.notify();
                }
            },
        )
        .detach();
        cx.observe_global_in::<Language>(window, |start, window, cx| {
            start.show_project(window, cx);
        })
        .detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();

        let (host, initial_revision) = {
            let state = desk.read(cx);
            (state.host().clone(), state.start_revision())
        };
        let (desk_mentions, of_files) = (desk.clone(), desk.clone());
        let words = cx.new(|cx| {
            let mut field =
                WordsField::with_hint(LINES, |l| l.example_of_a_wish(), &host, window, cx);
            field.set_files(move |cx| {
                let project = of_files.read(cx).trusted_start_project();
                Desk::list_files(&of_files, project, None, cx)
            });
            field.set_mentions(move |cx| {
                let state = desk_mentions.read(cx);
                project_room_mention_candidates(
                    state.trusted_start_project(),
                    state.workbench(),
                    cx.language(),
                )
            });
            field
        });
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&words, window, |start, _, event, window, cx| match event {
            Wrote::Go { .. } => start.begin(window, cx),
            Wrote::Refused(refused) => {
                (start.desk).update(cx, |desk, cx| desk.refuse(refused.clone(), cx));
            }
            Wrote::Wants(_) | Wrote::Change => {}
        })
        .detach();
        window.focus(&words.focus_handle(cx), cx);

        let default_device = host.default_device_name();
        let device_name = cx.new(|cx| InputState::new(window, cx).default_value(default_device));
        let pairing_code = cx.new(|cx| InputState::new(window, cx).placeholder("mia1-…"));
        cx.subscribe_in(
            &pairing_code,
            window,
            |start, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => start.connect(window, cx),
                InputEvent::Change => {
                    start.connect_problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let mut start = Self {
            desk: desk.clone(),
            projects,
            known_projects: Vec::new(),
            shown_project: None,
            awaited_project: None,
            words,
            wish: None,
            setup: None,
            is_sending: false,
            connects_elsewhere: false,
            device_name,
            pairing_code,
            connecting: false,
            connect_problem: None,
            was_showing: true,
            seen_revision: initial_revision,
            _connecting_task: None,
        };
        start.sync_projects(window, cx);
        cx.observe_in(desk, window, |start, _, window, cx| {
            start.follow(window, cx)
        })
        .detach();
        start
    }

    /// Lets the user pick a folder, which becomes a project and is the chosen one then.
    fn add_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let start = cx.weak_entity();
        let chosen = move |folder, window: &mut Window, cx: &mut App| {
            start
                .update(cx, |start, cx| start.add_folder(folder, window, cx))
                .ok();
        };
        service_files::choose_path(host, PathTarget::Folder, chosen, window, cx);
    }

    fn add_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // The service may know the folder by another path.
        let host = self.desk.read(cx).host().clone();
        let found = host.list_folder(Some(folder), cx);
        cx.spawn_in(window, async move |start, cx| {
            let found = found.await;
            start
                .update_in(cx, |start, window, cx| match found {
                    Ok(listing) => {
                        start.awaited_project = Some(listing.path.clone());
                        let add = ProjectCommand::Add(listing.path);
                        start.desk.update(cx, |desk, cx| desk.send(add, cx));
                        start.sync_projects(window, cx);
                    }
                    Err(refused) => {
                        (start.desk).update(cx, |desk, cx| desk.refuse(refused, cx));
                    }
                })
                .ok();
        })
        .detach();
    }

    fn sync_projects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let added = self.awaited_project.as_ref().and_then(|path| {
            let mut projects = self.desk.read(cx).workbench().projects.iter();
            projects.find(|it| it.path == *path).map(|it| it.id)
        });
        if added.is_some() {
            self.awaited_project = None;
            self.desk
                .update(cx, |desk, cx| desk.select_start_project(added, cx));
        }
        let (known, chosen) = {
            let state = self.desk.read(cx);
            let projects = &state.workbench().projects;
            let name = |project: &Project| (project.id, project.name.clone().into());
            let known: Vec<_> = projects.iter().map(name).collect();
            let chosen = state.start_project();
            if known == self.known_projects && chosen == self.shown_project {
                return;
            }
            (known, chosen)
        };
        self.known_projects = known;
        self.shown_project = chosen;
        self.show_project(window, cx);
    }

    /// Shows the projects to choose from, and which one is chosen.
    fn show_project(&self, window: &mut Window, cx: &mut Context<Self>) {
        let known = self.known_projects.iter();
        let at = known
            .clone()
            .position(|(id, _)| Some(*id) == self.shown_project);
        let mut named: Vec<_> = known
            .map(|(id, name)| Named(Some(*id), name.clone()))
            .collect();
        named.push(Named(None, cx.language().add_another_project().into()));
        self.projects.update(cx, |projects, cx| {
            projects.set_items(named, window, cx);
            projects.set_selected_index(at.map(IndexPath::new), window, cx);
        });
    }

    /// How the bot of the next task is run. `None` if the user has blocked every agent.
    fn setup(&self, cx: &mut App) -> Option<Setup> {
        let settings = self.desk.read(cx).agent_settings();
        if let Some(setup) = &self.setup
            && !settings.is_blocked(&setup.agent.agent)
        {
            return Some(setup.clone());
        }
        let templates = template_settings(&self.desk, cx);
        let mut templates = effective_enabled_templates(&templates, cx.language()).into_iter();
        let agent = templates.find(|it| it.id == LEAD).and_then(|it| it.agent);
        let agents = self.desk.read(cx).agents().clone();
        let is_there = |choice: &AgentChoice| {
            agents.update(cx, |agents, cx| !agents.is_missing(&choice.agent, cx))
        };
        let Some(agent) = agent.filter(is_there) else {
            return usual_setup(&self.desk, cx);
        };
        Some(Setup {
            agent: agent.clone(),
            ..Setup::of(agent.agent, &settings)
        })
    }

    /// The controls that change how the bot is run: what it may do, and its agent and model.
    fn setup_chips(&self, setup: &Setup, cx: &mut Context<Self>) -> (AnyElement, AnyElement) {
        let start = cx.weak_entity();
        let change = move |setup: Setup, cx: &mut App| {
            start
                .update(cx, |start, cx| {
                    start.setup = Some(setup);
                    cx.notify();
                })
                .ok();
        };
        let id = &setup.agent.agent;
        let usual = self.desk.read(cx).agent_settings().mode(id);
        let agents = self.desk.read(cx).agents().clone();
        let profile = agents.read(cx).profile(id).cloned();
        let models = agents.update(cx, |agents, cx| {
            // To ask an agent for its models takes a while, and they are only wanted for the name
            // of the one that is chosen.
            let is_chosen = setup.agent.selection != Selection::default();
            let models = is_chosen.then(|| agents.models(id, cx).cloned());
            models.flatten().and_then(Result::ok).unwrap_or_default()
        });
        let offered = profile
            .as_ref()
            .map_or(Vec::new(), |it| setup.permissions(it, usual).to_vec());
        let permission = {
            let (before, change) = (setup.clone(), change.clone());
            let change = move |permission, cx: &mut App| {
                let setup = before.clone();
                change(
                    Setup {
                        permission,
                        ..setup
                    },
                    cx,
                );
            };
            permission_choice(setup.permission, offered, None, change, cx)
        };
        let chosen = words_of(&setup.agent.selection, None, &models);
        let trigger = agent_chip(id, profile.as_ref(), &chosen, Room::Enough, cx);
        let (desk, setup) = (self.desk.clone(), setup.clone());
        let on_change: OnChange = Rc::new(move |setup, _, cx| change(setup, cx));
        let agent = Popover::new("model")
            .anchor(Anchor::BottomRight)
            .trigger(trigger)
            .content(move |_, window, cx| agent_menu(&desk, &setup, on_change.clone(), window, cx));
        (permission, agent.into_any_element())
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_projects(window, cx);
        let (showing, revision) = {
            let desk = self.desk.read(cx);
            (desk.is_on_start(), desk.start_revision())
        };
        let requested_again = revision != self.seen_revision;
        self.seen_revision = revision;
        if showing && (!self.was_showing || requested_again) && !window.has_active_dialog(cx) {
            let focus = if self.is_brand_new(cx) && self.connects_elsewhere {
                self.pairing_code.focus_handle(cx)
            } else {
                self.words.focus_handle(cx)
            };
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.was_showing = showing;
        cx.notify();
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.connecting {
            return;
        }
        let code = self.pairing_code.read(cx).value().trim().to_owned();
        if code.is_empty() {
            return;
        }
        let host = self.desk.read(cx).host().clone();
        let name = self.device_name.read(cx).value().trim().to_owned();
        let name = if name.is_empty() {
            host.default_device_name()
        } else {
            name
        };
        self.connecting = true;
        self.connect_problem = None;
        cx.notify();
        let task = host.connect_device(&name, &code, cx);
        self._connecting_task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = task.await;
            this.update_in(cx, |this, _, cx| {
                this.connecting = false;
                if let Err(problem) = outcome {
                    this.connect_problem = Some(problem);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn is_brand_new(&self, cx: &App) -> bool {
        let desk = self.desk.read(cx);
        let wb = desk.workbench();
        desk.host().is_here()
            && wb.projects.is_empty()
            && wb.bots.is_empty()
            && wb.sessions.is_empty()
    }

    fn where_choice(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let selected = usize::from(self.connects_elsewhere);
        let this = cx.weak_entity();
        choice(
            "where-to-work",
            [l.work_here(), l.connect_to_another_computer()],
            selected,
            move |nth, window, cx| {
                this.update(cx, |this, cx| {
                    this.connects_elsewhere = nth == 1;
                    this.connect_problem = None;
                    if this.connects_elsewhere {
                        this.pairing_code
                            .update(cx, |input, cx| input.focus(window, cx));
                    } else {
                        window.focus(&this.words.focus_handle(cx), cx);
                    }
                    cx.notify();
                })
                .ok();
            },
            cx,
        )
    }

    fn connect_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let has_code = !self.pairing_code.read(cx).value().trim().is_empty();
        let label = if self.connecting {
            l.connecting_device()
        } else {
            l.connect_device()
        };
        let connect_btn = main_button("connect-device", label)
            .disabled(self.connecting || !has_code)
            .on_click(cx.listener(|this, _, window, cx| this.connect(window, cx)));
        let lines = [
            FormLine::new(
                l.name_of_this_device(),
                text_field(&self.device_name, l.name_of_this_device(), cx),
            ),
            FormLine::new(
                l.pairing_code(),
                text_field(&self.pairing_code, l.pairing_code(), cx),
            ),
        ];
        div()
            .id("connect-elsewhere")
            .test_support()
            .v_flex()
            .max_w(pt(580.))
            .gap(pt(12.))
            .child(heading(l.connect_to_another_computer()).greeting())
            .child(
                spoken(l.enter_pairing_code_about())
                    .reading()
                    .text_color(p.soft),
            )
            .child(form(lines, cx))
            .children(self.connect_problem.as_ref().map(|problem| {
                let text = l.connect_error(problem);
                div()
                    .id("connect-problem")
                    .role(Role::Alert)
                    .aria_label(text.clone())
                    .test_support()
                    .list()
                    .font_weight(STRONG)
                    .text_color(p.red.text)
                    .child(spoken(text))
            }))
            .child(div().h_flex().justify_end().child(connect_btn))
    }

    /// Starts a fresh isolated task session in the chosen trusted project and opens it once ready.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_sending {
            return;
        }
        let Some(project) = self.desk.read(cx).trusted_start_project() else {
            return;
        };
        let setup = self.setup(cx);
        if agent_hurdle(&self.desk, setup.as_ref(), cx).is_some() {
            return;
        }
        let words = Words {
            wish: self.wish,
            ..self.words.read(cx).said(cx)
        };
        if words.is_empty() {
            return;
        }
        self.is_sending = true;
        cx.notify();
        let id: SessionId = Uuid::now_v7().into();
        let command = ProjectCommand::StartSession {
            id,
            project,
            words,
            setup: self.setup.clone(),
        };
        let sent = self.desk.update(cx, |desk, cx| {
            desk.await_session(id, cx);
            desk.order(command, cx)
        });
        cx.spawn_in(window, async move |start, cx| {
            let ok = sent.await;
            start
                .update_in(cx, |start, window, cx| {
                    start.is_sending = false;
                    if ok {
                        start.wish = None;
                        start
                            .words
                            .update(cx, |field, cx| field.write(Words::default(), window, cx));
                    } else {
                        start.desk.update(cx, |desk, _| desk.cancel_awaited(id));
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    fn field(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let has_words = !self.words.read(cx).is_empty(cx);
        let name = l.project();
        let projects = select(&self.projects, name, cx).placeholder(name);
        let setup = self.setup(cx);
        let agent_hurdle = agent_hurdle(&self.desk, setup.as_ref(), cx);
        let is_able = agent_hurdle.is_none();
        let desk = self.desk.read(cx);
        let agent = setup.as_ref().map(|setup| &setup.agent.agent);
        let project = desk.trusted_start_project();
        // Neither what mia does by itself nor what a shell does is the beginning of a task.
        let commands = agent.map(|agent| {
            let commands = desk.commands(agent, project).iter();
            let commands = commands.filter(|it| !it.built_in.is_some_and(BuiltIn::is_mias));
            commands.cloned().collect()
        });
        let known = agent.and_then(|agent| desk.agents().read(cx).profile(agent));
        let capabilities = known.and_then(|it| it.chat.clone());
        let capabilities = capabilities.map(|it| Capabilities {
            runs_commands: false,
            ..it
        });
        self.words.update(cx, |words, _| {
            words.write_to(commands.unwrap_or_default(), capabilities.as_ref());
        });
        let (permission, agent) = setup.map(|it| self.setup_chips(&it, cx)).unzip();
        let this = cx.weak_entity();
        let add_project = move |window: &mut Window, cx: &mut App| {
            this.update(cx, |start, cx| start.add_project(window, cx))
                .ok();
        };
        let (hurdle, is_ready) = {
            let state = self.desk.read(cx);
            let chosen = state
                .start_project()
                .and_then(|id| state.workbench().project(id));
            let hurdle =
                agent_hurdle.or_else(|| project_hurdle(&self.desk, chosen, add_project, cx));
            let has_project = state.trusted_start_project().is_some();
            (hurdle, !self.is_sending && is_able && has_project)
        };
        let this = cx.weak_entity();
        let mode = task_mode_choice(
            self.wish,
            move |wish, _, cx| {
                this.update(cx, |start, cx| {
                    start.wish = wish;
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        let begin = main_icon_button("begin", Icon::Send.filled(), l.begin());
        let begin = circle(begin)
            .disabled(!(is_ready && has_words))
            .on_click(cx.listener(|start, _, _, cx| {
                start.words.update(cx, |words, cx| words.go(false, cx));
            }));
        let add = icon_button("add", Icon::Add.regular(), l.add_files()).on_click(cx.listener(
            |start, _, window, cx| {
                (start.words).update(cx, |words, cx| words.add_files(window, cx));
            },
        ));
        let pictures = WordsField::pictures(&self.words, cx);
        let words = WordsField::text(&self.words, cx)
            .aria_label(l.what_is_to_be_done())
            .appearance(false);
        div()
            .v_flex()
            .flex_none()
            .gap(pt(12.))
            .child(
                div()
                    .v_flex()
                    .p(pt(8.))
                    .gap(pt(8.))
                    .field_card(cx)
                    .children(pictures.map(|it| it.px(pt(8.)).pt(pt(4.))))
                    .child(words)
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .gap(pt(6.))
                            .child(add)
                            .child(div().w(pt(160.)).child(projects.w_full()))
                            .child(mode)
                            .children(permission)
                            .child(
                                div()
                                    .h_flex()
                                    .flex_auto()
                                    .justify_end()
                                    .gap(pt(6.))
                                    .children(agent)
                                    .child(begin),
                            ),
                    ),
            )
            .children(hurdle)
    }

    /// Quiet strip below the field showing enabled built-in role pills and the link to Bot
    /// templates.
    fn roles_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let settings = template_settings(&self.desk, cx);
        let enabled = effective_enabled_templates(&settings, l);
        let enabled_count = enabled.len();
        let builtins: Vec<_> = enabled.into_iter().filter(|tpl| tpl.builtin).collect();
        let mut preview: Vec<_> = PREVIEW_ROLES
            .iter()
            .filter_map(|id| builtins.iter().find(|tpl| tpl.id == *id))
            .collect();
        for tpl in &builtins {
            if preview.len() >= PREVIEW_ROLES.len() {
                break;
            }
            if !preview.iter().any(|picked| picked.id == tpl.id) {
                preview.push(tpl);
            }
        }
        let pills = preview.into_iter().map(|tpl| {
            spoken(tpl.position.clone())
                .px(pt(8.))
                .py(pt(2.))
                .rounded(radius::CONTROL)
                .bg(p.quiet)
                .label()
                .text_color(p.soft)
        });
        let desk = self.desk.clone();
        let manage = small_button("manage-templates", l.manage_templates())
            .ghost()
            .icon(Icon::Team.regular())
            .on_click(move |_, _, cx| {
                desk.update(cx, |desk, cx| desk.open_settings(Spot::Templates, cx));
            });
        let desk_direct = self.desk.clone();
        let direct = small_button("direct-session", l.direct_session())
            .ghost()
            .icon(Icon::NewSession.regular())
            .on_click(move |_, window, cx| {
                super::new_session::open(&desk_direct, window, cx);
            });
        div()
            .h_flex()
            .flex_none()
            .flex_wrap()
            .justify_between()
            .gap(pt(8.))
            .mt(pt(14.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .child(
                        spoken(l.roles_ready_on_demand(enabled_count))
                            .second()
                            .text_color(p.faint),
                    )
                    .children(pills),
            )
            .child(
                div()
                    .h_flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(pt(4.))
                    .child(direct)
                    .child(manage),
            )
    }
}

/// Those who look over the edge of the field: how large each of them is, and how far from the
/// first.
const CROWD: [(Character, f32, f32); 6] = [
    (Character::Person(Person::Astronaut), 92., 0.),
    (Character::Animal(Animal::Cat), 84., 70.),
    (Character::Person(Person::Chef), 98., 134.),
    (Character::Person(Person::Elder), 90., 214.),
    (Character::Animal(Animal::Fox), 88., 286.),
    (Character::Person(Person::Star), 94., 356.),
];

/// From this width of the window on, in points, they have room beside the greeting.
const ROOM_FOR_CROWD: f32 = 1060.;

fn crowd() -> impl IntoElement {
    let (_, size, left) = CROWD[CROWD.len() - 1];
    let busts = CROWD.map(|(character, size, left)| {
        let bust = bust(character, pt(size));
        bust.absolute().bottom_0().left(pt(left))
    });
    div()
        .relative()
        .flex_none()
        .w(pt(left + size))
        .h_full()
        .mr(pt(14.))
        .children(busts)
}

impl Render for Start {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let is_new = self.is_brand_new(cx);
        let switcher = is_new.then(|| {
            div()
                .h_flex()
                .flex_none()
                .pb(pt(16.))
                .child(self.where_choice(cx))
        });
        if is_new && self.connects_elsewhere {
            return div()
                .id("start")
                .v_flex()
                .size_full()
                .overflow_y_scroll()
                .px(pt(16.))
                .py(pt(24.))
                .child(div().flex_1())
                .child(
                    div()
                        .v_flex()
                        .w_full()
                        .max_w(pt(580.))
                        .mx_auto()
                        .children(switcher)
                        .child(self.connect_card(cx)),
                )
                .child(div().flex_1());
        }
        let has_room = cx.points(window.viewport_size().width) >= ROOM_FOR_CROWD;
        let greeting = div()
            .flex_1()
            .min_w_0()
            .pb(pt(16.))
            .child(heading(l.what_to_do_today()).greeting())
            .child(spoken(l.how_to_begin()).reading().text_color(p.soft));
        let field = self.field(cx);
        div()
            .id("start")
            .v_flex()
            .size_full()
            .overflow_y_scroll()
            .px(pt(16.))
            .py(pt(24.))
            .drag_over::<ExternalPaths>(|over, _, _, cx| over.bg(cx.palette().quiet))
            .on_drop(cx.listener(|start, files: &ExternalPaths, window, cx| {
                (start.words).update(cx, |words, cx| words.add(Thing::files(files), window, cx));
            }))
            .child(div().flex_1())
            .child(
                div()
                    .v_flex()
                    .w_full()
                    .max_w(pt(820.))
                    .mx_auto()
                    .children(switcher)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_end()
                            .h(pt(98.))
                            .child(greeting)
                            .children(has_room.then(crowd)),
                    )
                    .child(field)
                    .child(self.roles_strip(cx)),
            )
            .child(div().flex_1())
    }
}
