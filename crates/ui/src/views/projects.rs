use std::{path::PathBuf, sync::Arc};

use gpui_kit::{
    component::{
        StyledExt as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{Leftover, Loss, Project, ProjectCommand, ProjectId};

use super::{head, new_session, page, settings::ask_once};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, MONO, STRONG, Surfaces as _,
    TextSize as _, button, icon_button, main_button, pt,
    service_files::{self, PathTarget},
    spoken, text_field,
    window::{
        desk::{Desk, Page},
        pane::Content,
    },
};

/// The folders the user has added, and whether agents may start in them.
pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let path = cx.new(|cx| InputState::new(window, cx).placeholder("/home/you/project"));
        cx.subscribe_in(
            &path,
            window,
            |projects: &mut Projects, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => projects.add(window, cx),
                InputEvent::Change => {
                    projects.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        Projects {
            desk: desk.clone(),
            path,
            problem: None,
        }
    })
    .into()
}

struct Projects {
    desk: Entity<Desk>,
    path: Entity<InputState>,
    problem: Option<Problem>,
}

/// Why a folder cannot be added.
#[derive(Clone, Copy, PartialEq)]
enum Problem {
    NoFolder,
    Known,
}

impl Projects {
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.path.read(cx).value();
        let trimmed = typed.trim();
        if trimmed.is_empty() {
            return self.choose(window, cx);
        }
        self.add_folder(PathBuf::from(trimmed), window, cx);
    }

    fn add_folder(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let checked = host.list_folder(Some(path), cx);
        cx.spawn_in(window, async move |projects, cx| {
            let checked = checked.await;
            projects
                .update_in(cx, |projects, window, cx| {
                    match checked {
                        Err(_) => projects.problem = Some(Problem::NoFolder),
                        Ok(listing) => {
                            let resolved = listing.path;
                            let is_known = projects
                                .desk
                                .read(cx)
                                .workbench()
                                .projects
                                .iter()
                                .any(|project| project.path == resolved);
                            if is_known {
                                projects.problem = Some(Problem::Known);
                            } else {
                                projects.problem = None;
                                let command = ProjectCommand::Add(resolved);
                                projects.desk.update(cx, |desk, cx| desk.send(command, cx));
                                projects
                                    .path
                                    .update(cx, |path, cx| path.set_value("", window, cx));
                            }
                        }
                    }
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    /// Lets the user pick the folder: in the system's own dialog when on the same machine, or on
    /// the service's machine when connected from elsewhere.
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let this = cx.weak_entity();
        service_files::choose_path(
            host,
            PathTarget::Folder,
            move |folder, window, cx| {
                this.update(cx, |projects, cx| projects.add_folder(folder, window, cx))
                    .ok();
            },
            window,
            cx,
        );
    }

    fn project(&self, project: &Project, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let id = project.id;
        let trust = {
            let desk = self.desk.clone();
            button("trust", l.trust_it()).on_click(move |_, _, cx| {
                let command = ProjectCommand::Trust {
                    project: id,
                    trusted: true,
                };
                desk.update(cx, |desk, cx| desk.send(command, cx));
            })
        };
        let remove = {
            let (desk, name) = (self.desk.clone(), project.name.clone());
            icon_button(
                "remove",
                Icon::Close.regular(),
                l.remove_this(&project.name),
            )
            .on_click(move |_, window, cx| {
                let contents = {
                    let workbench = desk.read(cx).workbench();
                    let spaces: Vec<_> = workbench.spaces_in(id).collect();
                    (!spaces.is_empty()).then(|| workbench.contents_of(&spaces))
                };
                let (desk, name) = (desk.clone(), name.clone());
                let remove = move |_: &mut Window, cx: &mut App| {
                    let command = ProjectCommand::Remove(id);
                    desk.update(cx, |desk, cx| desk.send(command, cx));
                };
                ask_once(
                    move |l| {
                        let goes = match contents {
                            None => l.project_goes_alone().to_owned(),
                            Some(contents) => l.project_goes_with(&l.contents(contents)),
                        };
                        (l.remove_from_mia(&name), goes, l.remove_this(&name))
                    },
                    remove,
                    window,
                    cx,
                );
            })
        };
        let standing = match project.trusted {
            true => l.trusted(),
            false => l.not_trusted(),
        };
        let next_steps = project.trusted.then(|| {
            let desk_room = self.desk.clone();
            let desk_session = self.desk.clone();
            div()
                .h_flex()
                .flex_none()
                .gap(pt(6.))
                .child(
                    main_button("open-project", l.open_project()).on_click(move |_, _, cx| {
                        desk_room.update(cx, |desk, cx| {
                            desk.open(Content::Room { project: id }, cx);
                        });
                    }),
                )
                .child(
                    button("new-session", l.new_session()).on_click(move |_, window, cx| {
                        new_session::open(&desk_session, window, cx)
                    }),
                )
        });
        let leftovers = project.leftovers.iter();
        let leftovers = leftovers.map(|leftover| self.leftover(id, leftover, cx));
        let row = div()
            .flex()
            .items_center()
            .gap(pt(12.))
            .px(pt(14.))
            .py(pt(10.))
            .child(Icon::Projects.regular().flex_none().text_color(p.soft))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(2.))
                    .child(
                        div()
                            .list()
                            .font_weight(STRONG)
                            .truncate()
                            .child(project.name.clone()),
                    )
                    .child(
                        spoken(project.path.display().to_string())
                            .label()
                            .text_color(p.faint)
                            .truncate(),
                    )
                    .child(spoken(standing).label().text_color(p.soft)),
            )
            .children(next_steps)
            .children((!project.trusted).then_some(trust))
            .child(remove);
        div()
            .id(ElementId::Uuid(id.into()))
            .role(Role::Group)
            .aria_label(project.name.clone())
            .test_support()
            .v_flex()
            .child(row)
            .children(leftovers)
    }

    /// What a deleted worker has left in a project, and what the user can do about it.
    fn leftover(
        &self,
        project: ProjectId,
        leftover: &Arc<Leftover>,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let Leftover { worktree, loss } = &**leftover;
        let branch = SharedString::from(worktree.branch.clone());
        let commit_lines: Vec<_> = loss
            .commits
            .iter()
            .map(|commit| {
                let short: String = commit.id.0.chars().take(7).collect();
                div()
                    .h_flex()
                    .gap(pt(6.))
                    .label()
                    .text_color(p.faint)
                    .child(div().font_family(MONO).child(short))
                    .child(spoken(commit.subject.clone()).text_color(p.soft))
            })
            .collect();
        let file_pills: Vec<_> = loss
            .files
            .iter()
            .map(|file| {
                spoken(file.display().to_string())
                    .label()
                    .font_family(MONO)
                    .text_color(p.faint)
            })
            .collect();
        let loss_summary = l.loss(loss);
        let is_here = self.desk.read(cx).host().is_here();
        let path = worktree.path.clone();
        let copy = {
            let copied = format!("{}\n{}", worktree.branch, worktree.path.display());
            button("copy", l.copy_branch_and_path()).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))
            })
        };
        let open = is_here.then(|| {
            button("open", l.open_the_folder()).on_click(move |_, _, cx| cx.open_with_system(&path))
        });
        let delete = {
            let (desk, leftover, branch) = (self.desk.clone(), leftover.clone(), branch.clone());
            button("delete", l.delete_worktree()).on_click(move |_, window, cx| {
                let (desk, leftover, branch) = (desk.clone(), leftover.clone(), branch.clone());
                let loss = leftover.loss.clone();
                let delete = move |_: &mut Window, cx: &mut App| {
                    let leftover = leftover.clone();
                    let command = ProjectCommand::Clear { project, leftover };
                    desk.update(cx, |desk, cx| desk.send(command, cx));
                };
                ask_once(
                    move |l| {
                        (
                            l.delete_worktree_question(&branch),
                            l.loss(&loss),
                            l.delete_for_good(),
                        )
                    },
                    delete,
                    window,
                    cx,
                );
            })
        };
        div()
            .id(branch.clone())
            .role(Role::Group)
            .aria_label(branch.clone())
            .test_support()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(pt(8.))
            // It stands below the name of its project.
            .pl(pt(40.))
            .pr(pt(12.))
            .pb(pt(12.))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    // Below this, the buttons go to a line of their own.
                    .min_w(pt(260.))
                    .gap(pt(2.))
                    .child(
                        div()
                            .h_flex()
                            .gap(pt(6.))
                            .list()
                            .child(Icon::Branch.regular().flex_none().text_color(p.soft))
                            .child(div().truncate().child(branch)),
                    )
                    .child(
                        spoken(l.and_then(l.left_by_a_worker(), &loss_summary))
                            .label()
                            .text_color(p.soft),
                    )
                    .when(!commit_lines.is_empty(), |col| {
                        col.child(div().v_flex().gap(pt(1.)).pt(pt(2.)).children(commit_lines))
                    })
                    .when(!file_pills.is_empty(), |col| {
                        col.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_x(pt(8.))
                                .gap_y(pt(2.))
                                .pt(pt(2.))
                                .children(file_pills),
                        )
                    }),
            )
            .child(copy)
            .children(open)
            .child(delete)
    }
}

impl Render for Projects {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench().clone();
        let projects = (workbench.projects.iter()).map(|project| self.project(project, cx));
        let mut list = div().v_flex();
        for (nth, project) in projects.enumerate() {
            if nth > 0 {
                list = list.child(div().h(pt(1.)).bg(p.line));
            }
            list = list.child(project);
        }
        let add = cx.listener(|projects, _: &ClickEvent, window, cx| projects.add(window, cx));
        let choose =
            cx.listener(|projects, _: &ClickEvent, window, cx| projects.choose(window, cx));
        page(
            "projects",
            head(l.page(Page::Projects), l.what_projects_are(), &self.desk),
            div()
                .gap(pt(12.))
                .child(
                    div()
                        .flex()
                        .gap(pt(6.))
                        .child(
                            div().flex_1().min_w_0().child(
                                text_field(&self.path, l.path_of_the_folder(), cx).id("path"),
                            ),
                        )
                        .child(button("choose", l.choose_a_folder()).on_click(choose))
                        .child(main_button("add", l.add_project()).on_click(add)),
                )
                .children(self.problem.map(|problem| {
                    div()
                        .id("problem")
                        .role(Role::Alert)
                        .aria_label(l.problem(problem))
                        .test_support()
                        .list()
                        .text_color(p.red.text)
                        .child(l.problem(problem))
                }))
                .when(!workbench.projects.is_empty(), |page| {
                    page.child(list.card(cx))
                }),
        )
    }
}

impl Language {
    fn problem(self, problem: Problem) -> &'static str {
        match problem {
            Problem::NoFolder => self.no_such_folder(),
            Problem::Known => self.folder_is_a_project_already(),
        }
    }

    /// What is nowhere else, so that it is gone once this is.
    fn loss(self, loss: &Loss) -> String {
        let named = |files: &[PathBuf]| (!files.is_empty()).then(|| self.files(files));
        let last = loss.commits.first();
        let losses = [
            named(&loss.files).map(|files| self.changes_in_no_commit(&files)),
            last.map(|last| self.commits_on_no_other_branch(loss.commits.len(), &last.subject)),
            named(&loss.repositories).map(|folders| self.repositories_not_looked_into(&folders)),
        ];
        let losses = losses.into_iter().flatten();
        let losses = losses.reduce(|first, next| self.and_then(&first, &next));
        losses.unwrap_or_default()
    }
}
