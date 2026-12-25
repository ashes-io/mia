//! Choosing a folder or an executable program on the service's computer from a window elsewhere.

use std::{path::PathBuf, rc::Rc};

use gpui_kit::{
    component::{
        StyledExt as _, WindowExt as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::FolderListing;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, Row, STRONG, Surfaces as _, TextSize as _,
    button, main_button, pt, spoken, text_field,
};

type Chosen = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

/// Opens a dialog that browses folders (or executable files when `want_executable` is `true`) on
/// the service's machine and passes the chosen path to `chosen`.
pub fn open(
    host: Rc<dyn Host>,
    want_executable: bool,
    chosen: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let chosen: Chosen = Rc::new(chosen);
    let picker = cx.new(|cx| Picker::new(host, want_executable, chosen, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .title(cx.language().choose_on_service())
            .w(px(520.))
            .child(picker.clone())
    });
}

struct Picker {
    host: Rc<dyn Host>,
    want_executable: bool,
    chosen: Chosen,
    path_input: Entity<InputState>,
    listing: Option<FolderListing>,
    problem: Option<String>,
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
                        this.problem = Some(cx.language().refused(&refused));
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
            .children(self.problem.as_ref().map(|problem| {
                spoken(problem.clone())
                    .list()
                    .font_weight(STRONG)
                    .text_color(p.red.text)
            }))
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
