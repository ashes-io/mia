use gpui_kit::{
    assets::IconName,
    component::{
        Icon, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    *,
};

use crate::ActivePalette as _;

/// An ordinary button. Its label says what happens, as in "Merge into main".
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    shaped(Button::new(id).label(label)).h(px(28.))
}

/// A button whose label somebody else has written. If there is no room for it, it breaks into
/// several lines, so that it can be read in full.
pub(super) fn tall_button(id: impl Into<ElementId>, label: SharedString) -> Button {
    let text = div().min_w_0().py(px(3.)).whitespace_normal();
    shaped(Button::new(id).accessibility_label(label.clone()))
        .child(text.child(label))
        .h_auto()
        .min_h(px(28.))
        .max_w_full()
}

pub(super) fn shaped(button: Button) -> Button {
    button
        .px(px(12.))
        // Every kind of button has an edge, because the focus ring colours it.
        .border_1()
        .font_weight(FontWeight::MEDIUM)
}

/// The one button that stands for what a view is for.
pub fn main_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    button(id, label).primary()
}

/// A button that shows only an icon. Its name appears as a tooltip and is read out.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    name: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .icon(Icon::new(icon))
        .tooltip(name)
        .ghost()
        .border_1()
        .size(px(28.))
}

/// The main button of a view that has no room for its label.
pub fn main_icon_button(
    id: impl Into<ElementId>,
    icon: IconName,
    name: impl Into<SharedString>,
) -> Button {
    icon_button(id, icon, name).primary()
}

/// A small button that shows a current setting and lets the user change it.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    Button::new(id)
        .label(label)
        .xsmall()
        .h(px(24.))
        .px(px(8.))
        .text_color(cx.palette().soft)
}
