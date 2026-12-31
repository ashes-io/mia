//! The dialog that gives something another name.

use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _, WindowExt as _,
        input::{InputEvent, InputState},
    },
    prelude::*,
    *,
};
use mia_domain::Refused;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, Measures as _, TextSize as _, button,
    height, main_button, pt, text_field, window::desk::Desk,
};

/// Keeps the new name.
type Save = Box<dyn Fn(String, &mut App) -> Task<Result<(), Refused>>>;

/// Lets the user change a name, which is `called` something like title.
pub fn open(
    desk: &Entity<Desk>,
    called: fn(Language) -> &'static str,
    current: String,
    save: impl Fn(String, &mut App) -> Task<Result<(), Refused>> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| Form::new(desk, called, current, Box::new(save), window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .w(cx.pixels(pt(360.)))
            .title(cx.language().rename())
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}

struct Form {
    desk: Entity<Desk>,
    called: fn(Language) -> &'static str,
    name: Entity<InputState>,
    save: Save,
    saving: Option<Task<()>>,
}

impl Form {
    fn new(
        desk: &Entity<Desk>,
        called: fn(Language) -> &'static str,
        current: String,
        save: Save,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(current));
        cx.subscribe_in(&name, window, |form, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => form.save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        let focused = name.clone();
        window.defer(cx, move |window, cx| {
            focused.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        });
        Self {
            desk: desk.clone(),
            called,
            name,
            save,
            saving: None,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if self.saving.is_some() || name.is_empty() {
            return;
        }
        let saved = (self.save)(name, cx);
        self.saving = Some(cx.spawn_in(window, async move |form, cx| {
            let outcome = saved.await;
            form.update_in(cx, |form, window, cx| {
                form.saving = None;
                match outcome {
                    Ok(()) => window.close_dialog(cx),
                    Err(refused) => form.desk.update(cx, |desk, cx| desk.refuse(refused, cx)),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let called = (self.called)(l);
        let is_saving = self.saving.is_some();
        let has_name = !self.name.read(cx).value().trim().is_empty();
        let label = div().label().text_color(cx.palette().soft).child(called);
        let cancel = button("cancel-rename", l.cancel())
            .disabled(is_saving)
            .on_click(|_, window, cx| window.close_dialog(cx));
        let save = main_button("save-name", l.save())
            .disabled(is_saving || !has_name)
            .on_click(cx.listener(|form, _, window, cx| form.save(window, cx)));
        div()
            .v_flex()
            .gap(pt(10.))
            .child(
                div()
                    .v_flex()
                    .gap(pt(4.))
                    .child(label)
                    .child(text_field(&self.name, called, cx).h(height::ROW)),
            )
            .child(
                div()
                    .h_flex()
                    .justify_end()
                    .gap(pt(6.))
                    .mt(pt(4.))
                    .child(cancel)
                    .child(save),
            )
    }
}
