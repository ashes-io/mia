//! Choosing paths on the service's machine, and staging files from this window's machine so the
//! service and its agents can read them by path.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::{
    component::{
        StyledExt as _, WindowExt as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{FolderListing, Refused, SessionId};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, Measures as _, Row, Surfaces as _,
    TextSize as _, album::Thing, button, main_button, problem_note, pt, spoken, text_field,
};

type Chosen = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

/// What kind of path on the service's machine the user is choosing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PathTarget {
    Folder,
    Executable,
}

/// Lets the user choose a folder or an executable program on the service's machine: through the
/// system's dialog when window and service share a machine that has one, or by browsing the
/// service's folders.
pub fn choose_path(
    host: Rc<dyn Host>,
    target: PathTarget,
    chosen: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let want_executable = target == PathTarget::Executable;
    let chosen: Chosen = Rc::new(chosen);
    if !host.is_here() {
        browse(host, want_executable, chosen, window, cx);
        return;
    }
    let prompt = cx.prompt_for_paths(PathPromptOptions {
        files: want_executable,
        directories: !want_executable,
        multiple: false,
        prompt: None,
    });
    window
        .spawn(cx, async move |cx| {
            let answer = prompt.await;
            cx.update(|window, cx| match answer {
                Ok(Ok(paths)) => {
                    for path in paths.into_iter().flatten() {
                        chosen(path, window, cx);
                    }
                }
                // The system has no such dialog.
                Ok(Err(_)) => browse(host, want_executable, chosen, window, cx),
                Err(_) => {}
            })
            .ok();
        })
        .detach();
}

/// Lets the user look through the folders of the service in a dialog of mia's own.
fn browse(
    host: Rc<dyn Host>,
    want_executable: bool,
    chosen: Chosen,
    window: &mut Window,
    cx: &mut App,
) {
    let is_here = host.is_here();
    let picker = cx.new(|cx| Picker::new(host, want_executable, chosen, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        let title = match is_here {
            true => l.choose_on_this_computer(),
            false => l.choose_on_service(),
        };
        dialog
            .title(title)
            .w(cx.pixels(pt(520.)))
            .on_ok(|_, _, _| false)
            .child(picker.clone())
    });
}

/// Puts a file from this window's machine where the service can read it, and tells its path there.
pub fn stage_file(
    host: Rc<dyn Host>,
    session: Option<SessionId>,
    file: PathBuf,
    cx: &App,
) -> Task<Result<PathBuf, Refused>> {
    if host.is_here() {
        return Task::ready(Ok(file));
    }
    let read = cx.background_spawn(async move { read_file(&file) });
    cx.spawn(async move |cx| {
        let (name, bytes) = read.await?;
        cx.update(|cx| host.keep_file(session, name, bytes, cx))
            .await
    })
}

/// Puts several files from this window's machine where the service can read them, in order.
pub fn stage_files(
    host: Rc<dyn Host>,
    session: Option<SessionId>,
    files: Vec<PathBuf>,
    cx: &App,
) -> Task<Result<Vec<PathBuf>, Refused>> {
    if host.is_here() || files.is_empty() {
        return Task::ready(Ok(files));
    }
    let read = cx.background_spawn(async move {
        files
            .iter()
            .map(|file| read_file(file))
            .collect::<Result<Vec<_>, _>>()
    });
    cx.spawn(async move |cx| {
        let loaded = read.await?;
        let mut paths = Vec::with_capacity(loaded.len());
        for (name, bytes) in loaded {
            let path = cx
                .update(|cx| host.keep_file(session, name, bytes, cx))
                .await?;
            paths.push(path);
        }
        Ok(paths)
    })
}

/// Puts a file or a picture where an agent in `session` can read it by path.
pub fn stage_for_session(
    host: Rc<dyn Host>,
    session: SessionId,
    thing: Thing,
    cx: &App,
) -> Task<Result<PathBuf, Refused>> {
    if let Some(file) = thing.other_file() {
        return stage_file(host, Some(session), file.to_owned(), cx);
    }
    let read = thing.read(cx);
    cx.spawn(async move |cx| {
        let picture = read.await?;
        let id = Uuid::now_v7().into();
        cx.update(|cx| host.keep_picture(session, id, picture, cx))
            .await
    })
}

fn read_file(file: &Path) -> Result<(String, Vec<u8>), Refused> {
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let bytes = std::fs::read(file).map_err(|error| Refused::Unreadable(error.to_string()))?;
    Ok((name, bytes))
}

struct Picker {
    host: Rc<dyn Host>,
    want_executable: bool,
    chosen: Chosen,
    path_input: Entity<InputState>,
    listing: Option<FolderListing>,
    problem: Option<Refused>,
    _loading: Option<Task<()>>,
}

impl Picker {
    fn new(
        host: Rc<dyn Host>,
        want_executable: bool,
        chosen: Chosen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path_input = cx.new(|cx| InputState::new(window, cx).placeholder("~"));
        cx.subscribe_in(
            &path_input,
            window,
            |this: &mut Self, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let typed = this.path_input.read(cx).value().trim().to_owned();
                    let next = (!typed.is_empty()).then(|| PathBuf::from(typed));
                    this.visit(next, window, cx);
                }
            },
        )
        .detach();
        let mut picker = Self {
            host,
            want_executable,
            chosen,
            path_input,
            listing: None,
            problem: None,
            _loading: None,
        };
        picker.visit(None, window, cx);
        picker
    }

    fn visit(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        let listed = self.host.list_folder(path, cx);
        self._loading = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = listed.await;
            this.update_in(cx, |this, window, cx| {
                match outcome {
                    Ok(listing) => {
                        let shown = listing.path.display().to_string();
                        this.path_input
                            .update(cx, |input, cx| input.set_value(shown, window, cx));
                        this.listing = Some(listing);
                    }
                    Err(refused) => {
                        this.problem = Some(refused);
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn finish(&self, path: PathBuf, window: &mut Window, cx: &mut App) {
        let chosen = self.chosen.clone();
        window.close_dialog(cx);
        chosen(path, window, cx);
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let parent = self.listing.as_ref().and_then(|it| it.parent.clone());
        let up =
            parent.map(|parent| {
                button("up", l.up_one_folder()).on_click(cx.listener(move |this, _, window, cx| {
                    this.visit(Some(parent.clone()), window, cx)
                }))
            });
        let entries: Vec<AnyElement> = self
            .listing
            .as_ref()
            .map(|listing| {
                listing
                    .entries
                    .iter()
                    .filter(|entry| entry.is_dir || (self.want_executable && entry.is_executable))
                    .enumerate()
                    .map(|(nth, entry)| {
                        let path = entry.path.clone();
                        let is_dir = entry.is_dir;
                        let icon = match is_dir {
                            true => Icon::Projects.regular().text_color(p.soft),
                            false => Icon::Terminal.regular().text_color(p.blue.text),
                        };
                        let this = cx.weak_entity();
                        Row::new(
                            ("remote-entry", nth),
                            entry.name.clone(),
                            move |_, window, cx| {
                                let path = path.clone();
                                this.update(cx, |this, cx| {
                                    if is_dir {
                                        this.visit(Some(path), window, cx);
                                    } else {
                                        this.finish(path, window, cx);
                                    }
                                })
                                .ok();
                            },
                        )
                        .icon(icon)
                        .into_any_element()
                    })
                    .collect()
            })
            .unwrap_or_default();

        let current_folder = self.listing.as_ref().map(|it| it.path.clone());
        let pick_folder = (!self.want_executable)
            .then_some(current_folder)
            .flatten()
            .map(|folder| {
                main_button("choose-folder", l.choose_this_folder()).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.finish(folder.clone(), window, cx);
                    },
                ))
            });

        div()
            .id("remote-picker")
            .test_support()
            .v_flex()
            .gap(pt(10.))
            .child(div().h_flex().gap(pt(6.)).children(up).child(
                div().flex_1().min_w_0().child(text_field(
                    &self.path_input,
                    l.path_of_the_folder(),
                    cx,
                )),
            ))
            .children(
                self.problem
                    .as_ref()
                    .map(|problem| problem_note(l.refused(problem), cx)),
            )
            .child(
                div()
                    .id("remote-entries")
                    .v_flex()
                    .max_h(pt(280.))
                    .overflow_y_scroll()
                    .p(pt(4.))
                    .well(cx)
                    .when(entries.is_empty(), |list| {
                        list.child(
                            spoken(l.empty_folder())
                                .p(pt(10.))
                                .list()
                                .text_color(p.faint),
                        )
                    })
                    .children(entries),
            )
            .child(
                div()
                    .h_flex()
                    .justify_end()
                    .gap(pt(6.))
                    .child(
                        button("cancel", l.cancel())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .children(pick_folder),
            )
    }
}
