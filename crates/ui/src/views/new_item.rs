use gpui_kit::{
    component::{
        Disableable as _, StyledExt as _, WindowExt as _,
        input::{InputEvent, InputState, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use mia_domain::{ItemCommand, NewItem, Space};
use uuid::Uuid;

use crate::{
    ActiveLanguage as _, ActivePalette as _, Measures as _, TextSize as _, button, height, hint,
    main_button, pt, text_field, window::desk::Desk,
};

/// Lets the user write down some work for a bot, and have it begun now or later.
pub fn open(space: Space, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let workbench = desk.read(cx).workbench().clone();
    let Some(known) = workbench.bot(space.bot).cloned() else {
        return;
    };
    let project = workbench.project_name(space.project);
    let paused = workbench.is_paused(space);
    let form = cx.new(|cx| Form::new(space, paused, desk, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let l = cx.language();
        let name = l.bot(&known);
        let title = match &project {
            Some(project) => l.new_item_in(&name, project),
            None => l.new_item_for(&name),
        };
        dialog
            .w(cx.pixels(pt(380.)))
            .title(title)
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}

struct Form {
    desk: Entity<Desk>,
    space: Space,
    /// A paused bot begins nothing.
    paused: bool,
    title: Entity<InputState>,
    done_means: Entity<TextareaState>,
}

impl Form {
    fn new(
        space: Space,
        paused: bool,
        desk: &Entity<Desk>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx));
        hint(&title, |l| l.example_of_an_item(), window, cx);
        let done_means = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8));
        hint(&done_means, |l| l.example_of_done(), window, cx);
        cx.subscribe_in(&title, window, |form, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => form.create(!form.paused, window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        title.update(cx, |title, cx| title.focus(window, cx));
        Self {
            desk: desk.clone(),
            space,
            paused,
            title,
            done_means,
        }
    }

    fn create(&mut self, begins: bool, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value().trim().to_owned();
        if title.is_empty() {
            return self.title.update(cx, |title, cx| title.focus(window, cx));
        }
        let id = Uuid::now_v7().into();
        let item = NewItem {
            id,
            owner: self.space,
            title,
            done_means: self.done_means.read(cx).value().trim().to_owned(),
        };
        self.desk.update(cx, |desk, cx| {
            desk.send(ItemCommand::Create(item), cx);
            if begins {
                desk.send(ItemCommand::Begin(id), cx);
            }
        });
        window.close_dialog(cx);
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let is_empty = self.title.read(cx).value().trim().is_empty();
        let line = |name: &'static str| {
            let name = div().label().text_color(p.soft).child(name);
            div().v_flex().gap(pt(4.)).child(name)
        };
        let title = l.what_is_to_be_done();
        let done = l.done_when();
        let later = l.note_it_for_later();
        let now = l.begin_now();
        let create = |begins| {
            cx.listener(move |form: &mut Self, _: &ClickEvent, window, cx| {
                form.create(begins, window, cx);
            })
        };
        let buttons = div().h_flex().justify_end().gap(pt(6.)).mt(pt(4.));
        let buttons = match self.paused {
            true => buttons.child(
                main_button("later", later)
                    .disabled(is_empty)
                    .on_click(create(false)),
            ),
            false => buttons
                .child(
                    button("later", later)
                        .disabled(is_empty)
                        .on_click(create(false)),
                )
                .child(
                    main_button("now", now)
                        .disabled(is_empty)
                        .on_click(create(true)),
                ),
        };
        div()
            .v_flex()
            .gap(pt(10.))
            .child(line(title).child(text_field(&self.title, title, cx).h(height::ROW)))
            .child(
                line(done).child(
                    Textarea::new(&self.done_means)
                        .aria_label(done)
                        .list()
                        .bg(p.card),
                ),
            )
            .child(buttons)
    }
}
