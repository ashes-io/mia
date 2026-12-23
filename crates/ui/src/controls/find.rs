use gpui_kit::{
    assets::IconName,
    component::{
        StyledExt as _,
        input::{Escape, InputEvent, InputState},
    },
    prelude::*,
    *,
};

use super::{icon_button, spoken, text_field};
use crate::{ActiveLanguage as _, ActivePalette as _, TextSize as _};

/// The field that finds text in what is below it, and goes from one place to the next. The newest
/// is at the bottom, so looking further means going up.
pub struct FindBar {
    input: Entity<InputState>,
    text: SharedString,
    result: SharedString,
    _changes: Subscription,
}

/// What the user wants found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Find {
    /// Another text, which can be empty.
    Text(SharedString),
    Earlier,
    Later,
    /// Nothing any more.
    Close,
}

impl EventEmitter<Find> for FindBar {}

impl FindBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.language().pick("Find", "查找");
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(name));
        let changes = cx.subscribe(&input, |bar, input, event: &InputEvent, cx| match event {
            InputEvent::Change => {
                // This is reported when Enter is pressed, too.
                let text = input.read(cx).value();
                if text != bar.text {
                    bar.text = text.clone();
                    cx.emit(Find::Text(text));
                }
            }
            InputEvent::PressEnter { shift: false, .. } => cx.emit(Find::Earlier),
            InputEvent::PressEnter { shift: true, .. } => cx.emit(Find::Later),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        Self {
            input,
            text: SharedString::default(),
            result: SharedString::default(),
            _changes: changes,
        }
    }

    /// Gives it the keyboard, ready for another text.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// Says what has been found. `None` is nothing.
    pub fn found(&mut self, found: Option<impl Into<SharedString>>, cx: &mut Context<Self>) {
        self.result = match found {
            Some(found) => found.into(),
            None if self.text.is_empty() => SharedString::default(),
            None => cx.language().pick("Not found", "没有找到").into(),
        };
        cx.notify();
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let result = (!self.result.is_empty()).then(|| {
            let result = spoken(self.result.clone()).label();
            result.flex_none().px(px(4.)).text_color(p.faint)
        });
        div()
            .h_flex()
            .occlude()
            .w(px(360.))
            .max_w_full()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.line)
            .bg(p.raised)
            .shadow_md()
            .on_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(Find::Close)))
            .child(
                text_field(&self.input, l.pick("Find", "查找"), cx)
                    .appearance(false)
                    .flex_1(),
            )
            .children(result)
            .child(
                icon_button("earlier", IconName::ChevronUp, l.pick("Earlier", "往前找"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Find::Earlier))),
            )
            .child(
                icon_button("later", IconName::ChevronDown, l.pick("Later", "往后找"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Find::Later))),
            )
            .child(
                icon_button("close", IconName::X, l.pick("Close", "关闭"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Find::Close))),
            )
    }
}
