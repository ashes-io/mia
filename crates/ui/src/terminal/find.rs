//! The bar that finds text in a terminal's output.

use gpui_kit::{
    assets::IconName,
    component::{
        h_flex,
        input::{Escape, InputEvent, InputState},
    },
    prelude::FluentBuilder as _,
    *,
};
use mia_terminal::Direction;

use super::{FindText, TerminalPane};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, icon_button, text_field,
};

pub(super) struct Find {
    input: Entity<InputState>,
    /// What is being looked for.
    text: SharedString,
    /// The text is nowhere in the output.
    missed: bool,
    _changes: Subscription,
}

impl Language {
    fn find(self) -> &'static str {
        self.pick("Find", "查找")
    }

    fn not_found(self) -> &'static str {
        self.pick("Not found", "没有找到")
    }

    fn find_earlier(self) -> &'static str {
        self.pick("Earlier", "往前找")
    }

    fn find_later(self) -> &'static str {
        self.pick("Later", "往后找")
    }

    fn close_find(self) -> &'static str {
        self.pick("Close", "关闭")
    }
}

impl TerminalPane {
    pub(super) fn open_find(&mut self, _: &FindText, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            find.input.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(cx.language().find()));
        input.update(cx, |input, cx| input.focus(window, cx));
        let changes = cx.subscribe(&input, |pane, _, event: &InputEvent, cx| match event {
            InputEvent::Change => pane.search(cx),
            // The newest output is at the bottom, so looking further means going up.
            InputEvent::PressEnter { shift: false, .. } => pane.find_next(Direction::Up, cx),
            InputEvent::PressEnter { shift: true, .. } => pane.find_next(Direction::Down, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let text = SharedString::default();
        self.find = Some(Find {
            input,
            text,
            missed: false,
            _changes: changes,
        });
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.terminal.search("");
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Looks for what is in the input. It also reports a change when Enter is pressed.
    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let text = find.input.read(cx).value();
        if text != find.text {
            self.terminal.search(&text);
            find.text = text;
            self.find_next(Direction::Up, cx);
        }
    }

    fn find_next(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let found = self.terminal.find(direction);
        if let Some(find) = &mut self.find {
            find.missed = !found && !find.text.is_empty();
        }
        cx.notify();
    }

    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let find = self.find.as_ref()?;
        let (language, palette) = (cx.language(), cx.palette());
        Some(
            h_flex()
                .occlude()
                .absolute()
                .top(px(8.))
                .right(px(14.))
                .w(px(320.))
                .gap(px(2.))
                .p(px(2.))
                .rounded(px(8.))
                .border_1()
                .border_color(palette.line)
                .bg(palette.raised)
                .shadow_md()
                .on_action(cx.listener(|pane, _: &Escape, window, cx| pane.close_find(window, cx)))
                .child(
                    text_field(&find.input, language.find(), cx)
                        .appearance(false)
                        .flex_1(),
                )
                .when(find.missed, |bar| {
                    let missed = div().px(px(4.)).label().text_color(palette.faint);
                    bar.child(missed.child(language.not_found()))
                })
                .child(
                    icon_button("earlier", IconName::ChevronUp, language.find_earlier())
                        .on_click(cx.listener(|pane, _, _, cx| pane.find_next(Direction::Up, cx))),
                )
                .child(
                    icon_button("later", IconName::ChevronDown, language.find_later()).on_click(
                        cx.listener(|pane, _, _, cx| pane.find_next(Direction::Down, cx)),
                    ),
                )
                .child(
                    icon_button("close", IconName::X, language.close_find())
                        .on_click(cx.listener(|pane, _, window, cx| pane.close_find(window, cx))),
                ),
        )
    }
}
