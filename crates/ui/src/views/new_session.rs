//! How a session of the user's own begins, and the dialog in which everything about it is chosen.

use gpui_kit::{
    component::{
        Disableable as _, IndexPath, StyledExt as _, WindowExt as _,
        select::{SelectEvent, SelectState},
    },
    prelude::*,
    *,
};
use mia_domain::{NewSession, Project, ProjectCommand, ProjectId, Setup, Words, Workbench};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Measures as _, Named, TextSize as _,
    bot::{agent_hurdle, setup_lines, usual_setup},
    button, form, main_button, pt, select, spoken,
    window::desk::{Desk, Page},
};

/// What the next direct session of the user is going to be: where it works, and how its agent is
/// run.
struct Beginning {
    desk: Entity<Desk>,
    projects: Entity<SelectState<Vec<Named<ProjectId>>>>,
    /// Those that can be chosen, as they are called.
    known: Vec<(ProjectId, SharedString)>,
    /// Nothing while the user has not added any.
    project: Option<ProjectId>,
    /// `None` while the user has chosen nothing.
    setup: Option<Setup>,
    is_beginning: bool,
}

impl Beginning {
    fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(desk, window, |this, _, window, cx| this.follow(window, cx))
            .detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        let projects = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        cx.subscribe(&projects, |this: &mut Self, _, event, cx| {
            let SelectEvent::Confirm(project) = event;
            this.project = *project;
            cx.notify();
        })
        .detach();
        let mut beginning = Self {
            desk: desk.clone(),
            projects,
            known: Vec::new(),
            project: None,
            setup: None,
            is_beginning: false,
        };
        beginning.follow(window, cx);
        beginning
    }

    /// Offers the projects that there are now, defaulting to `Desk::start_project`.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let (known, chosen, at) = {
            let state = self.desk.read(cx);
            let projects = &state.workbench().projects;
            let name = |project: &Project| (project.id, project.name.clone().into());
            let known: Vec<_> = projects.iter().map(name).collect();
            if known == self.known {
                return;
            }
            let is_there = |id: &ProjectId| projects.iter().any(|project| project.id == *id);
            let chosen = self
                .project
                .filter(is_there)
                .or_else(|| state.start_project());
            let at = projects.iter().position(|it| Some(it.id) == chosen);
            (known, chosen, at)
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
    }

    fn project<'a>(&self, workbench: &'a Workbench) -> Option<&'a Project> {
        workbench.project(self.project?)
    }

    /// How its agent is run. `None` if the user has blocked every agent.
    fn setup(&self, cx: &mut App) -> Option<Setup> {
        self.setup.clone().or_else(|| usual_setup(&self.desk, cx))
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

    fn is_ready(&self, cx: &mut App) -> bool {
        !self.is_beginning && self.session(cx).is_some()
    }

    /// Begins it, opens it and gives its agent the first words. Tells whether it has begun.
    fn begin(&mut self, words: Words, cx: &mut Context<Self>) -> Task<bool> {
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
    fn projects(&self, cx: &App) -> impl IntoElement + Styled + use<> {
        let name = cx.language().project();
        select(&self.projects, name, cx).placeholder(name)
    }

    /// What has to be done before anything can begin, with the button for it.
    fn hurdle(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let desk = self.desk.clone();
        let add = move |window: &mut Window, cx: &mut App| {
            window.close_dialog(cx);
            desk.update(cx, |desk, cx| desk.go(Page::Projects, cx));
        };
        let project = self.project(self.desk.read(cx).workbench());
        project_hurdle(&self.desk, project, add, cx)
    }

    /// The lines of a [`form`] that change how the agent is run.
    fn setup_lines(
        &self,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<FormLine> {
        let Some(setup) = self.setup(cx) else {
            let hurdle = agent_hurdle(&self.desk, None, cx);
            return vec![FormLine::new(cx.language().agent(), div().children(hurdle))];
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

/// Prompt and action button shown when no project exists yet, which `add` helps with, or the
/// chosen project is untrusted.
pub(super) fn project_hurdle(
    desk: &Entity<Desk>,
    project: Option<&Project>,
    add: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<Div> {
    let l = cx.language();
    let desk = desk.clone();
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
            main_button("add-project", l.add_a_project())
                .on_click(move |_, window, cx| add(window, cx)),
        ),
    };
    let words = spoken(words).list().text_color(cx.palette().soft);
    Some(
        div()
            .v_flex()
            .items_start()
            .gap(pt(6.))
            .child(words)
            .child(button),
    )
}

/// Lets the user open a session of their own, with no bot in it.
pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let beginning = cx.new(|cx| Beginning::new(desk, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .w(cx.pixels(pt(580.)))
            .title(cx.language().new_session())
            .child(beginning.clone())
    });
}

impl Render for Beginning {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let hurdle = self.hurdle(cx).map(IntoElement::into_any_element);
        let dialog = div().v_flex().gap(pt(12.));
        let Some(project) = self.project.is_some().then(|| self.projects(cx).w_full()) else {
            return dialog.children(hurdle);
        };
        let is_ready = self.is_ready(cx);
        let mut lines = vec![FormLine::new(l.project(), project).note(hurdle)];
        lines.extend(self.setup_lines(false, window, cx));
        let start = main_button("start", l.start_the_session())
            .disabled(!is_ready)
            .on_click(cx.listener(|beginning, _, window, cx| {
                let begun = beginning.begin(Words::default(), cx);
                window
                    .spawn(cx, async move |cx| {
                        if begun.await {
                            cx.update(|window, cx| window.close_dialog(cx)).ok();
                        }
                    })
                    .detach();
            }));
        dialog
            .child(form(lines, cx))
            .child(div().flex().justify_end().child(start))
    }
}
