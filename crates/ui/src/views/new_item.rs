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
    ActiveLanguage as _, ActivePalette as _, Language, Measures as _, TextSize as _, button,
    height, language::amid, main_button, pt, text_field, window::desk::Desk,
};

/// Lets the user write down some work for a bot, and have it begun now or later.
pub fn open(space: Space, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let l = cx.language();
    let workbench = desk.read(cx).workbench().clone();
    let Some(known) = workbench.bot(space.bot) else {
        return;
    };
    let title = l.new_item_for(&l.bot(known));
    let paused = workbench.is_paused(space);
    let form = cx.new(|cx| Form::new(space, paused, desk, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .w(cx.pixels(pt(380.)))
            .title(title.clone())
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
        let l = cx.language();
        let title = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(l.pick("Speed up the start of the app", "比如：让应用启动得更快"))
        });
        let done_means = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 8)
                .placeholder(l.pick(
                    "The window is there within a second, measured ten times.",
                    "比如：窗口一秒内出现，测过十次。",
                ))
        });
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
        let title = l.pick("What is to be done", "要做什么");
        let done = l.pick("Done when", "怎样算完成");
        let later = l.pick("Note it for later", "先记下来");
        let now = l.pick("Begin now", "现在开始");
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

impl Language {
    pub fn new_item_for(self, bot: &str) -> String {
        match self {
            Self::English => format!("New item for {bot}"),
            Self::Chinese => format!("交给{}的新事项", amid(bot)),
        }
    }
}
