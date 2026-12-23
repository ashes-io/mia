use std::path::{Path, PathBuf};

use gpui_kit::{
    assets::IconName,
    component::{
        Icon, StyledExt as _, WindowExt as _,
        dialog::DialogButtonProps,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{Project, ProjectCommand};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, button, heading, icon_button,
    main_button, spoken, text_field, window::desk::Desk,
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
        if typed.trim().is_empty() {
            return self.choose(window, cx);
        }
        self.add_folder(&in_home(typed.trim()), window, cx);
    }

    fn add_folder(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let known = |project: &Project| project.path == path;
        self.problem = if !path.is_absolute() || !path.is_dir() {
            Some(Problem::NoFolder)
        } else if self.desk.read(cx).workbench().projects.iter().any(known) {
            Some(Problem::Known)
        } else {
            None
        };
        if self.problem.is_none() {
            let command = ProjectCommand::Add(path.into());
            self.desk.update(cx, |desk, cx| desk.send(command, cx));
            self.path
                .update(cx, |path, cx| path.set_value("", window, cx));
        }
        cx.notify();
    }

    /// Lets the user pick the folder in the system's own dialog. Where there is none, the field
    /// for the path is still there.
    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |projects, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            projects
                .update_in(cx, |projects, window, cx| {
                    for path in paths {
                        projects.add_folder(&path, window, cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    fn project(&self, project: &Project, cx: &App) -> impl IntoElement + use<> {
        let l = cx.language();
        let p = cx.palette();
        let id = project.id;
        let trust = {
            let desk = self.desk.clone();
            button("trust", l.pick("Trust it", "信任")).on_click(move |_, _, cx| {
                let command = ProjectCommand::Trust {
                    project: id,
                    trusted: true,
                };
                desk.update(cx, |desk, cx| desk.send(command, cx));
            })
        };
        let remove = {
            let (desk, name) = (self.desk.clone(), project.name.clone());
            icon_button("remove", IconName::X, l.remove(&project.name)).on_click(
                move |_, window, cx| {
                    let (desk, name) = (desk.clone(), name.clone());
                    window.open_alert_dialog(cx, move |dialog, _, _| {
                        let desk = desk.clone();
                        dialog
                            .confirm()
                            .title(l.remove_question(&name))
                            .description(l.pick(
                                "The folder and everything in it stay as they are.",
                                "文件夹和里面的内容都不会动。",
                            ))
                            .button_props(
                                DialogButtonProps::default()
                                    .ok_text(l.remove(&name))
                                    .cancel_text(l.pick("Keep it", "保留")),
                            )
                            .on_ok(move |_, _, cx| {
                                let command = ProjectCommand::Remove(id);
                                desk.update(cx, |desk, cx| desk.send(command, cx));
                                true
                            })
                    });
                },
            )
        };
        let standing = match project.trusted {
            true => l.pick(
                "Trusted: agents may start here",
                "已信任，agent 可以在这里启动",
            ),
            false => l.pick(
                "Not trusted: no agent starts here, because the folder can bring hooks and \
                 servers that would run",
                "未信任：文件夹里可能带有会自动运行的 hook 和服务，所以 agent 不会在这里启动",
            ),
        };
        div()
            .id(ElementId::Uuid(id.into()))
            .role(Role::Group)
            .aria_label(project.name.clone())
            .test_support()
            .flex()
            .items_center()
            .gap(px(14.))
            .p(px(14.))
            .child(
                Icon::new(IconName::Folder)
                    .size(px(18.))
                    .flex_none()
                    .text_color(p.soft),
            )
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .name()
                            .font_weight(FontWeight::MEDIUM)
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
            .children((!project.trusted).then_some(trust))
            .child(remove)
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
                list = list.child(div().h(px(1.)).bg(p.line));
            }
            list = list.child(project);
        }
        let add = cx.listener(|projects, _: &ClickEvent, window, cx| projects.add(window, cx));
        let choose =
            cx.listener(|projects, _: &ClickEvent, window, cx| projects.choose(window, cx));
        div().id("projects").size_full().overflow_y_scroll().child(
            div()
                .v_flex()
                .w_full()
                .max_w(px(740.))
                .mx_auto()
                .px(px(24.))
                .pt(px(28.))
                .pb(px(24.))
                .gap(px(14.))
                .child(
                    div()
                        .v_flex()
                        .gap(px(4.))
                        .child(heading(l.pick("Projects", "项目")))
                        .child(
                            spoken(l.pick(
                                "The folders your bots may work in.",
                                "bot 可以在这些文件夹里干活。",
                            ))
                            .name()
                            .text_color(p.soft),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            div().flex_1().min_w_0().child(
                                text_field(
                                    &self.path,
                                    l.pick("Path of the folder", "文件夹的路径"),
                                    cx,
                                )
                                .id("path"),
                            ),
                        )
                        .child(button("choose", l.pick("Choose…", "选择…")).on_click(choose))
                        .child(main_button("add", l.pick("Add project", "添加项目")).on_click(add)),
                )
                .children(self.problem.map(|problem| {
                    div()
                        .id("problem")
                        .role(Role::Alert)
                        .aria_label(l.problem(problem))
                        .test_support()
                        .list()
                        .text_color(p.removed)
                        .child(l.problem(problem))
                }))
                .when(!workbench.projects.is_empty(), |page| {
                    page.child(
                        list.rounded(px(10.))
                            .border_1()
                            .border_color(p.line)
                            .bg(p.raised),
                    )
                }),
        )
    }
}

/// The path as the user means it when they begin it with their home folder.
fn in_home(typed: &str) -> PathBuf {
    match (typed.strip_prefix('~'), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches('/')),
        _ => typed.into(),
    }
}

impl Language {
    fn problem(self, problem: Problem) -> &'static str {
        match problem {
            Problem::NoFolder => self.pick(
                "There is no such folder. Give its full path, such as /home/you/project.",
                "没有这个文件夹。请写完整路径，比如 /home/you/project。",
            ),
            Problem::Known => self.pick(
                "This folder is already one of your projects.",
                "这个文件夹已经添加过了。",
            ),
        }
    }

    pub(super) fn remove(self, project: &str) -> String {
        match self {
            Self::English => format!("Remove {project}"),
            Self::Chinese => format!("移除 {project}"),
        }
    }

    pub(super) fn remove_question(self, project: &str) -> String {
        match self {
            Self::English => format!("Remove {project} from mia?"),
            Self::Chinese => format!("把 {project} 从 mia 移除？"),
        }
    }
}
