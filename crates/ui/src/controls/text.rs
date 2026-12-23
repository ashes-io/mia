use gpui_kit::{assets::IconName, base::SelectableText, component::Icon, prelude::*, *};

use crate::{ActivePalette as _, TextSize as _};

/// The one heading of a view.
pub fn heading(text: impl Into<SharedString>) -> impl Styled + IntoElement {
    read_out(Role::Heading, text.into()).heading()
}

/// Text that stands for itself, and that screen readers find. Text inside a control needs none
/// of this, because the control has a name.
pub fn spoken(text: impl Into<SharedString>) -> impl Styled + IntoElement {
    read_out(Role::Label, text.into())
}

/// A quiet line beside what matters more.
pub fn note<W: Into<SharedString>>(
    icon: IconName,
    words: W,
    cx: &App,
) -> impl IntoElement + use<W> {
    let p = cx.palette();
    let words = words.into();
    div()
        .id(ElementId::Name(words.clone()))
        .role(Role::Label)
        .aria_label(words.clone())
        .test_support()
        .flex()
        .gap(px(8.))
        .py(px(6.))
        .list()
        .text_color(p.soft)
        .child(
            Icon::new(icon)
                .size(px(14.))
                .mt(px(3.))
                .flex_none()
                .text_color(p.faint),
        )
        .child(
            div()
                .min_w_0()
                .child(SelectableText::new("words", words).in_paint_order()),
        )
}

fn read_out(role: Role, text: SharedString) -> impl Styled + IntoElement {
    div()
        .id(ElementId::Name(text.clone()))
        .role(role)
        .aria_label(text.clone())
        .test_support()
        .child(text)
}
