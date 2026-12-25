use gpui_kit::{
    component::{
        Icon as Drawing, Sizable as _,
        button::{Button, ButtonVariants as _},
    },
    *,
};

use crate::{ActivePalette as _, PLAIN, STRONG, TextSize as _, height, pt, radius};

/// An ordinary button. Its label says what happens, as in "Merge into main".
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    let words = div().min_w_0().truncate().child(label.clone());
    let button = shaped(Button::new(id).accessibility_label(label)).child(words.detail());
    giving_way(button, height::CONTROL, 12.)
}

/// A button that stands inside a row, a card or a line of text.
pub fn small_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    let words = div().min_w_0().truncate().child(label.clone());
    let button = shaped(Button::new(id).accessibility_label(label)).child(words.second());
    giving_way(button.small(), height::SMALL, 10.)
}

/// Pressed, it gives way a little on every side. What is around it stays where it is. This takes the
/// margins of the button, so a distance to others comes from what is around it.
fn giving_way(button: Button, height: Rems, padding: f32) -> Button {
    button.h(height).px(pt(padding)).active(move |pressed| {
        pressed
            .mx(pt(1.))
            .my(pt(0.5))
            .px(pt(padding - 1.))
            .h(height - pt(1.))
    })
}

/// A button whose label somebody else has written. If there is no room for it, it breaks into
/// several lines, so that it can be read in full.
pub(super) fn tall_button(id: impl Into<ElementId>, label: SharedString) -> Button {
    let text = div().min_w_0().py(pt(4.)).whitespace_normal().detail();
    shaped(Button::new(id).accessibility_label(label.clone()))
        .child(text.child(label))
        .h_auto()
        .min_h(height::CONTROL)
        .max_w_full()
}

pub(super) fn shaped(button: Button) -> Button {
    round(button)
        .secondary()
        .px(pt(12.))
        // Every kind of button has an edge, because the focus ring colours it.
        .border_1()
        .border_color(transparent_black())
        .font_weight(STRONG)
}

/// The library's own `rounded` takes pixels.
fn round(button: Button) -> Button {
    Styled::rounded(button, radius::CONTROL)
}

/// The one button that stands for what a view is for.
pub fn main_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    button(id, label).primary()
}

/// A button that shows only an icon. Its name appears as a tooltip and is read out.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<Drawing>,
    name: impl Into<SharedString>,
) -> Button {
    round(Button::new(id))
        .icon(icon.into())
        .tooltip(name)
        .ghost()
        .border_1()
        .size(height::SMALL)
}

/// The main button of a view that has no room for its label.
pub fn main_icon_button(
    id: impl Into<ElementId>,
    icon: impl Into<Drawing>,
    name: impl Into<SharedString>,
) -> Button {
    icon_button(id, icon, name).primary()
}

/// A button that shows what is chosen with a picture and more than a word. What is in it comes from
/// the caller, so its name has to be said here.
pub fn picture_button(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Button {
    shaped(Button::new(id).accessibility_label(name))
        .h(height::CONTROL)
        .max_w_full()
        .pl(pt(6.))
        .pr(pt(7.))
        .font_weight(PLAIN)
}

/// Sending alone is a circle.
pub fn circle(button: Button) -> Button {
    let size = pt(28.);
    Styled::rounded(button.size(size), size / 2.)
}

/// A quiet button that shows a current setting and lets the user change it.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, cx: &App) -> Button {
    pictured_chip(id, None::<Drawing>, label, cx)
}

/// A chip with something before its label that is no icon, such as the tile of an agent.
pub fn pictured_chip(
    id: impl Into<ElementId>,
    picture: Option<impl IntoElement>,
    label: impl Into<SharedString>,
    cx: &App,
) -> Button {
    let label = label.into();
    let words = div().min_w_0().truncate().child(label.clone());
    round(Button::new(id))
        .accessibility_label(label)
        .children(picture)
        .child(words.detail())
        .small()
        .ghost()
        .border_1()
        .font_weight(PLAIN)
        .h(height::SMALL)
        .px(pt(7.))
        .text_color(cx.palette().soft)
}
