use gpui_kit::{prelude::*, *};

use crate::TextSize as _;

/// The one heading of a view.
pub fn heading(text: impl Into<SharedString>) -> impl Styled + IntoElement {
    read_out(Role::Heading, text.into()).heading()
}

/// Text that stands for itself, and that screen readers find. Text inside a control needs none
/// of this, because the control has a name.
pub fn spoken(text: impl Into<SharedString>) -> impl Styled + IntoElement {
    read_out(Role::Label, text.into())
}

fn read_out(role: Role, text: SharedString) -> impl Styled + IntoElement {
    div()
        .id(ElementId::Name(text.clone()))
        .role(role)
        .aria_label(text.clone())
        .test_support()
        .child(text)
}
