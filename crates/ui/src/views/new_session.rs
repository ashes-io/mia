//! How a session of the user's own begins, and the dialog in which everything about it is chosen.

use gpui_kit::{
    component::{
        Disableable as _, IndexPath, StyledExt as _, WindowExt as _,
        select::{SelectEvent, SelectState},
    },
    prelude::*,
    *,
};
use mia_domain::{NewSession, Project, ProjectCommand, ProjectId, Words, Workbench};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Measures as _, Named, TextSize as _,
    bot::{Setup, setup_lines},
    button, form, main_button, pt, select, spoken,
    window::desk::{Desk, Page},
};

/// What the next session of the user is going to be: where it works, and how its agent is run.
pub struct Beginning {
    desk: Entity<Desk>,
    projects: Entity<SelectState<Vec<Named<ProjectId>>>>,
    /// Those that can be chosen, as they are called.
    known: Vec<(ProjectId, SharedString)>,
    /// Nothing while the user has not added any.
    project: Option<ProjectId>,
    /// Whether changing `project` here updates `Desk::selected_start_project`.
    syncs_start_project: bool,
    /// `None` while the user has chosen nothing.
    setup: Option<Setup>,
    is_beginning: bool,
}

impl Beginning {
    pub fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(desk, false, window, cx)
    }

    pub fn for_start(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::build(desk, true, window, cx)
    }

    fn build(
        desk: &Entity<Desk>,
        syncs_start_project: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(desk, window, |this, _, window, cx| this.follow(window, cx))
            .detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        let projects = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        cx.subscribe(&projects, |this: &mut Self, _, event, cx| {
            let SelectEvent::Confirm(project) = event;
            this.project = *project;
            if this.syncs_start_project {
                this.desk
                    .update(cx, |desk, cx| desk.set_selected_start_project(*project, cx));
            }
            cx.notify();
        })
        .detach();
        let mut beginning = Self {
            desk: desk.clone(),
            projects,
            known: Vec::new(),
            project: None,
            syncs_start_project,
            setup: None,
            is_beginning: false,
        };
        beginning.follow(window, cx);
        beginning
    }

    /// Offers the projects that there are now.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let (known, chosen, at, needs_sync) = {
            let state = self.desk.read(cx);
            let projects = &state.workbench().projects;
            let name = |project: &Project| (project.id, project.name.clone().into());
            let known: Vec<_> = projects.iter().map(name).collect();
            if known == self.known {
                return;
            }
            let is_there = |id: &ProjectId| projects.iter().any(|project| project.id == *id);
            let chosen = self.project.filter(is_there).or_else(|| {
                // Whoever looks at a project most likely means the same one.
                let selected = state.selected_start_project().filter(is_there);
                let current = state
                    .current()
                    .and_then(|session| session.project)
                    .filter(is_there);
                let trusted = || projects.iter().find(|project| project.trusted);
                let likely = || trusted().or(projects.first()).map(|project| project.id);
                selected.or(current).or_else(likely)
            });
            let at = projects.iter().position(|it| Some(it.id) == chosen);
            let needs_sync = self.syncs_start_project && state.selected_start_project() != chosen;
            (known, chosen, at, needs_sync)
        };
        self.project = chosen;
        let named = known
            .iter()
            .map(|(id, name)| Named(*id, name.clone()))
            .collect();
        self.projects.update(cx, |projects, cx| {
            projects.set_items(named, window, cx);
            projects.set_selected_index(at.map(IndexPath::new), window, cx);
        });
        self.known = known;
        if needs_sync {
            self.desk
                .update(cx, |desk, cx| desk.set_selected_start_project(chosen, cx));
        }
    }

    /// Selects `project` if it is currently known.
    pub fn select_project(
        &mut self,
        project: ProjectId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.follow(window, cx);
        let Some(at) = self.known.iter().position(|(id, _)| *id == project) else {
            return;
        };
        self.project = Some(project);
        self.projects.update(cx, |projects, cx| {
            projects.set_selected_index(Some(IndexPath::new(at)), window, cx);
        });
        if self.syncs_start_project {
            self.desk.update(cx, |desk, cx| {
                desk.set_selected_start_project(Some(project), cx);
            });
        }
        cx.notify();
    }

    fn project<'a>(&self, workbench: &'a Workbench) -> Option<&'a Project> {
        workbench.project(self.project?)
    }

    /// The trusted project currently chosen, if any.
    pub fn trusted_project(&self, cx: &App) -> Option<ProjectId> {
        let workbench = self.desk.read(cx).workbench();
        self.project(workbench)
            .filter(|project| project.trusted)
            .map(|project| project.id)
    }

    /// How its agent is run. `None` if mia knows no agent at all.
    pub fn setup(&self, cx: &mut App) -> Option<Setup> {
        self.setup.clone().or_else(|| Setup::usual(&self.desk, cx))
    }

    fn session(&self, cx: &mut App) -> Option<NewSession> {
        let workbench = self.desk.read(cx).workbench().clone();
        let project = self.project(&workbench).filter(|project| project.trusted)?;
        let setup = self.setup(cx)?;
        Some(NewSession {
            id: Uuid::now_v7().into(),
            project: project.id,
            agent: setup.agent,
            mode: setup.mode,
            permission: setup.permission,
        })
    }

    pub fn is_ready(&self, cx: &mut App) -> bool {
        !self.is_beginning && self.session(cx).is_some()
    }

    /// Begins it, opens it and gives its agent the first words. Tells whether it has begun.
    pub fn begin(&mut self, words: Words, cx: &mut Context<Self>) -> Task<bool> {
        let session = self.session(cx).filter(|_| !self.is_beginning);
        let Some(session) = session else {
            return Task::ready(false);
        };
        self.is_beginning = true;
        cx.notify();
        let desk = &self.desk;
        let begun = desk.update(cx, |desk, cx| desk.begin(session, words, cx));
        cx.spawn(async move |this, cx| {
            let has_begun = begun.await;
            this.update(cx, |this, cx| {
                this.is_beginning = false;
                cx.notify();
            })
            .ok();
            has_begun
        })
    }

    /// The control that chooses among the projects.
    pub fn projects(&self, cx: &App) -> impl IntoElement + Styled + use<> {
        let name = cx.language().project();
        select(&self.projects, name, cx).placeholder(name)
    }

    /// What has to be done before anything can begin, with the button for it.
    pub fn hurdle(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let l = cx.language();
        let desk = self.desk.clone();
        let project = self.project(desk.read(cx).workbench());
        let (words, button) = match project.map(|project| (project.id, project.trusted)) {
            Some((_, true)) => return None,
            Some((project, false)) => {
                let trust = button("trust", l.trust_this_project());
                let command = ProjectCommand::Trust {
                    project,
                    trusted: true,
                };
                (
                    l.project_not_trusted(),
                    trust.on_click(move |_, _, cx| {
                        desk.update(cx, |desk, cx| desk.send(command.clone(), cx));
                    }),
                )
            }
            None => (
                l.no_project_yet(),
                main_button("add-project", l.add_a_project()).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    desk.update(cx, |desk, cx| desk.go(Page::Projects, cx));
                }),
            ),
        };
        let words = spoken(words).list().text_color(cx.palette().soft);
        let hurdle = div().v_flex().items_start().gap(pt(6.));
        Some(hurdle.child(words).child(button))
    }

    /// The lines of a [`form`] that change how the agent is run.
    pub fn setup_lines(
        &self,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<FormLine> {
        let Some(setup) = self.setup(cx) else {
            return Vec::new();
        };
        let this = cx.weak_entity();
        let change = move |setup, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.setup = Some(setup);
                cx.notify();
            })
            .ok();
        };
        setup_lines(&self.desk, &setup, narrow, change, window, cx)
    }
}

/// Lets the user open a session of their own, with no bot in it.
pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let beginning = cx.new(|cx| Beginning::new(desk, window, cx));
    let form = cx.new(|cx| {
        cx.observe(&beginning, |_, _, cx| cx.notify()).detach();
        Form(beginning)
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .w(cx.pixels(pt(580.)))
            .title(cx.language().new_session())
            .child(form.clone())
    });
}

struct Form(Entity<Beginning>);

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let beginning = self.0.clone();
        let (hurdle, project, is_ready) = beginning.update(cx, |beginning, cx| {
            let hurdle = beginning.hurdle(cx).map(IntoElement::into_any_element);
            let project = beginning.project.is_some();
            let project = project.then(|| beginning.projects(cx).w_full());
            (hurdle, project, beginning.is_ready(cx))
        });
        let dialog = div().v_flex().gap(pt(12.));
        let Some(project) = project else {
            return dialog.children(hurdle);
        };
        let mut lines = vec![FormLine::new(l.project(), project).note(hurdle)];
        lines.extend(beginning.update(cx, |it, cx| it.setup_lines(false, window, cx)));
        let start = main_button("start", l.start_the_session())
            .disabled(!is_ready)
            .on_click(move |_, window, cx| {
                let begun = beginning.update(cx, |it, cx| it.begin(Words::default(), cx));
                let close = window.spawn(cx, async move |cx| {
                    if begun.await {
                        cx.update(|window, cx| window.close_dialog(cx)).ok();
                    }
                });
                close.detach();
            });
        dialog
            .child(form(lines, cx))
            .child(div().flex().justify_end().child(start))
    }
}
