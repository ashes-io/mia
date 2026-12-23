use gpui_kit::{
    component::{
        Disableable as _, IndexPath, StyledExt as _, WindowExt as _,
        select::{SelectEvent, SelectItem, SelectState},
    },
    prelude::*,
    *,
};
use mia_domain::{NewSession, Project, ProjectCommand, ProjectId, SessionCommand};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, TextSize as _,
    bot::{Setup, setup_lines},
    button, form, main_button, select, spoken,
    window::desk::{Desk, Page, Place},
};

/// Lets the user open a session of their own, with no bot in it.
pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let title = cx.language().pick("New session", "新会话");
    let form = cx.new(|cx| Form::new(desk, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.w(px(700.)).title(title).child(form.clone())
    });
}

struct Form {
    desk: Entity<Desk>,
    projects: Entity<SelectState<Vec<ProjectItem>>>,
    /// Nothing while the user has not added any.
    project: Option<ProjectId>,
    /// `None` while the user has chosen nothing.
    setup: Option<Setup>,
    starting: Option<Task<()>>,
}

#[derive(Clone)]
struct ProjectItem(ProjectId, SharedString);

impl SelectItem for ProjectItem {
    type Value = ProjectId;

    fn title(&self) -> SharedString {
        self.1.clone()
    }

    fn value(&self) -> &ProjectId {
        &self.0
    }
}

impl Form {
    fn new(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();

        let state = desk.read(cx);
        let known = &state.workbench().projects;
        // Whoever looks at a project most likely means the same one.
        let current = state.current().and_then(|session| session.project);
        let likely = current.or_else(|| {
            let trusted = known.iter().find(|project| project.trusted);
            trusted.or(known.first()).map(|project| project.id)
        });
        let at = known.iter().position(|project| Some(project.id) == likely);
        let item = |project: &Project| ProjectItem(project.id, project.name.clone().into());
        let items: Vec<_> = known.iter().map(item).collect();
        let projects = cx.new(|cx| SelectState::new(items, at.map(IndexPath::new), window, cx));
        cx.subscribe(&projects, |form: &mut Self, _, event, cx| {
            let SelectEvent::Confirm(project) = event;
            form.project = *project;
            cx.notify();
        })
        .detach();
        Self {
            desk: desk.clone(),
            projects,
            project: likely,
            setup: None,
            starting: None,
        }
    }

    fn start(
        &mut self,
        project: ProjectId,
        setup: Setup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.starting.is_some() {
            return;
        }
        let id = Uuid::now_v7().into();
        let session = NewSession {
            id,
            project,
            agent: setup.agent,
            mode: setup.mode,
            permission: setup.permission,
        };
        let started = self.desk.update(cx, |desk, cx| {
            desk.await_session(id, cx);
            desk.order(SessionCommand::Start(session), cx)
        });
        self.starting = Some(cx.spawn_in(window, async move |form, cx| {
            let has_started = started.await;
            form.update_in(cx, |form, window, cx| {
                form.starting = None;
                if has_started {
                    window.close_dialog(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench().clone();
        let project = self.project.and_then(|project| workbench.project(project));
        let Some(project) = project else {
            let desk = self.desk.clone();
            let words = l.pick(
                "A session works in a project, and there is none yet.",
                "会话要在一个项目里进行，现在还没有项目。",
            );
            let add = main_button("add-project", l.pick("Add a project", "添加项目")).on_click(
                move |_, window, cx| {
                    window.close_dialog(cx);
                    desk.update(cx, |desk, cx| desk.go(Place::Page(Page::Projects), cx));
                },
            );
            return div()
                .v_flex()
                .items_start()
                .gap(px(14.))
                .child(spoken(words).name().text_color(p.soft))
                .child(add);
        };
        let (id, trusted) = (project.id, project.trusted);
        let name = l.pick("Project", "项目");
        let trust = (!trusted).then(|| {
            let desk = self.desk.clone();
            let words = l.pick(
                "Not trusted yet. The folder can bring hooks and servers that would run.",
                "还没有信任它：文件夹里可能带有会自动运行的 hook 和服务。",
            );
            let trust = button("trust", l.pick("Trust this project", "信任这个项目")).on_click(
                move |_, _, cx| {
                    let command = ProjectCommand::Trust {
                        project: id,
                        trusted: true,
                    };
                    desk.update(cx, |desk, cx| desk.send(command, cx));
                },
            );
            div()
                .v_flex()
                .items_start()
                .gap(px(8.))
                .child(spoken(words).list().text_color(p.soft))
                .child(trust)
        });
        let projects = select(&self.projects, name, cx).w_full();
        let mut lines = vec![FormLine::new(name, projects).note(trust)];
        let setup = self.setup.clone();
        let setup = setup.or_else(|| Setup::usual(&self.desk, cx));
        if let Some(setup) = &setup {
            let this = cx.weak_entity();
            lines.extend(setup_lines(
                &self.desk,
                setup,
                false,
                move |setup, _, cx| {
                    this.update(cx, |form, cx| {
                        form.setup = Some(setup);
                        cx.notify();
                    })
                    .ok();
                },
                window,
                cx,
            ));
        }
        let start = main_button("start", l.pick("Start the session", "开始会话"))
            .disabled(!trusted || setup.is_none() || self.starting.is_some())
            .on_click(cx.listener(move |form, _, window, cx| {
                if let Some(setup) = setup.clone() {
                    form.start(id, setup, window, cx);
                }
            }));
        div()
            .v_flex()
            .gap(px(14.))
            .child(form(lines, cx))
            .child(div().flex().justify_end().child(start))
    }
}
