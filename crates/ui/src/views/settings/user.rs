//! How the user appears in mia, and their cross-project global memory.

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _,
        button::ButtonVariants as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::{
    MemoryCommand, MemoryFilter, MemoryId, MemoryKind, MemoryRecord, MemoryScope, MemoryTier,
    PictureId,
};

use super::{
    live_line,
    page::{group, page},
    words::Problem,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Icon, LiveText, NoPicture, Surfaces as _,
    TextSize as _, button, form, hint, icon_button, photograph::choose_picture, pt, small_button,
    spoken, text_field, user_picture, window::desk::Desk,
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let name = {
        let known = desk.read(cx).user().name.unwrap_or_default();
        let desk = desk.clone();
        let use_name = move |name: &str, cx: &mut App| {
            let name = (!name.is_empty()).then(|| name.to_owned());
            desk.update(cx, |desk, cx| desk.change_user(|user| user.name = name, cx));
            Ok(())
        };
        let name = LiveText::new(known, "", use_name, window, cx);
        let input = name.read(cx).input().clone();
        hint(&input, |l| l.you(), window, cx);
        name
    };
    let note_input = cx.new(|cx| InputState::new(window, cx));
    hint(&note_input, |l| l.add_memory_note(), window, cx);
    cx.new(|cx| {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.observe(&note_input, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &note_input,
            window,
            |this: &mut Page, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_global_memory(window, cx);
                }
            },
        )
        .detach();
        let mut page = Page {
            desk: desk.clone(),
            name,
            choosing: None,
            problem: None,
            global_memories: Vec::new(),
            note_input,
            _loading_memory: None,
        };
        page.load_global_memory(cx);
        page
    })
    .into()
}

struct Page {
    desk: Entity<Desk>,
    name: Entity<LiveText<Problem>>,
    /// Goes on until a picture is chosen and kept.
    choosing: Option<Task<()>>,
    problem: Option<NoPicture>,
    global_memories: Vec<MemoryRecord>,
    note_input: Entity<InputState>,
    _loading_memory: Option<Task<()>>,
}

impl Page {
    fn load_global_memory(&mut self, cx: &mut Context<Self>) {
        let host = self.desk.read(cx).host().clone();
        let task = host.list_memory(
            MemoryFilter {
                scopes: vec![MemoryScope::Global],
                tier: None,
                kind: None,
                topic: None,
                include_expired: false,
                limit: 100,
            },
            cx,
        );
        self._loading_memory = Some(cx.spawn(async move |this, cx| {
            let records = task.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.global_memories = records;
                cx.notify();
            })
            .ok();
        }));
    }

    fn add_global_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.note_input.read(cx).value().trim().to_owned();
        if content.is_empty() {
            return;
        }
        self.note_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        let ordered = self.desk.update(cx, |desk, cx| {
            desk.order(
                MemoryCommand::Upsert {
                    scope: MemoryScope::Global,
                    tier: MemoryTier::LongTerm,
                    kind: MemoryKind::Semantic,
                    topic: None,
                    slot_key: None,
                    content,
                    citations: Vec::new(),
                    ttl_days: None,
                    pinned: false,
                },
                cx,
            )
        });
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.load_global_memory(cx)).ok();
            }
        })
        .detach();
    }

    fn pin_global_memory(&mut self, id: MemoryId, pinned: bool, cx: &mut Context<Self>) {
        let ordered = self.desk.update(cx, |desk, cx| {
            desk.order(MemoryCommand::Pin { id, pinned }, cx)
        });
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.load_global_memory(cx)).ok();
            }
        })
        .detach();
    }

    fn remove_global_memory(&mut self, id: MemoryId, cx: &mut Context<Self>) {
        let ordered = self
            .desk
            .update(cx, |desk, cx| desk.order(MemoryCommand::Remove { id }, cx));
        cx.spawn(async move |this, cx| {
            if ordered.await {
                this.update(cx, |this, cx| this.load_global_memory(cx)).ok();
            }
        })
        .detach();
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        let chosen = choose_picture(&self.desk, cx);
        self.choosing = Some(cx.spawn(async move |page, cx| {
            let Some(chosen) = chosen.await else { return };
            page.update(cx, |page, cx| {
                page.problem = chosen.as_ref().err().cloned();
                if let Ok((id, _)) = chosen {
                    page.set_picture(Some(id), cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn set_picture(&self, picture: Option<PictureId>, cx: &mut App) {
        (self.desk).update(cx, |desk, cx| {
            desk.change_user(|user| user.picture = picture, cx)
        });
    }

    /// Where everything is that mia keeps.
    fn folder(&self, cx: &App) -> FormLine {
        let l = cx.language();
        let is_here = self.desk.read(cx).host().is_here();
        let folder = self.desk.read(cx).folder().to_owned();
        let path = spoken(folder.display().to_string()).code().min_w_0();
        let open = is_here.then(|| {
            button("open-folder", l.open_the_folder())
                .on_click(move |_, _, cx| cx.open_with_system(&folder))
        });
        let control = div()
            .v_flex()
            .items_end()
            .gap(pt(6.))
            .child(path)
            .children(open);
        FormLine::new(l.folder(), control).hint(l.what_the_folder_of_mia_holds())
    }

    fn global_memory_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let mut card = div().id("global-memory").test_support().v_flex().card(cx);
        for (nth, rec) in self.global_memories.iter().enumerate() {
            if nth > 0 {
                card = card.child(div().h(pt(1.)).bg(p.line));
            }
            let id = rec.id;
            let pinned = rec.pinned;
            let pin_label = if pinned {
                l.unpin_memory()
            } else {
                l.pin_memory()
            };
            card = card.child(
                div()
                    .h_flex()
                    .gap(pt(8.))
                    .px(pt(12.))
                    .py(pt(9.))
                    .child(spoken(rec.content.clone()).flex_1().min_w_0().list())
                    .child(
                        small_button(ElementId::named_usize("global-pin", nth), pin_label)
                            .ghost()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pin_global_memory(id, !pinned, cx);
                            })),
                    )
                    .child(
                        icon_button(
                            ElementId::named_usize("global-remove", nth),
                            Icon::Remove,
                            l.delete_it(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_global_memory(id, cx);
                        })),
                    ),
            );
        }
        if !self.global_memories.is_empty() {
            card = card.child(div().h(pt(1.)).bg(p.line));
        }
        let can_add = !self.note_input.read(cx).value().trim().is_empty();
        card.child(
            div()
                .h_flex()
                .gap(pt(8.))
                .px(pt(12.))
                .py(pt(10.))
                .child(div().flex_1().min_w_0().child(text_field(
                    &self.note_input,
                    l.add_memory_note(),
                    cx,
                )))
                .child(
                    button("add-global-memory", l.add())
                        .disabled(!can_add)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.add_global_memory(window, cx);
                        })),
                ),
        )
        .into_any_element()
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let user = self.desk.read(cx).user();
        let name = user.name.as_deref().unwrap_or(l.you());
        let choose = button("choose", l.choose_picture())
            .on_click(cx.listener(|page, _, _, cx| page.choose(cx)));
        let remove = user.picture.is_some().then(|| {
            button("remove", l.remove_picture())
                .on_click(cx.listener(|page, _, _, cx| page.set_picture(None, cx)))
        });
        let picture = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(user_picture(name, user.picture, pt(48.), cx))
            .child(choose)
            .children(remove);
        let problem = self.problem.as_ref().map(|it| l.no_picture(it));
        let lines = [
            live_line(l.your_name(), &self.name, l, cx),
            FormLine::new(l.your_picture(), picture).problem(problem),
        ];
        page(l.name_and_picture(), l.you_only_here())
            .left([group(l.how_you_appear(), form(lines, cx))])
            .right([
                group(l.your_data(), form([self.folder(cx)], cx)),
                group(l.global_memory(), self.global_memory_card(cx))
                    .about(l.what_global_memory_is()),
            ])
    }
}
