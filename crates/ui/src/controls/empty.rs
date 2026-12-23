use gpui_kit::{component::StyledExt as _, *};

use crate::{ActivePalette as _, TextSize as _, face::sleeper};

/// What a view shows when it has nothing to show: a sleeping head, what is the case, and what
/// the user could do about it. A button can be added as a child.
pub fn empty_state(title: impl Into<SharedString>, hint: impl Into<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .v_flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .p(px(24.))
        .child(sleeper(px(56.), cx).mb(px(8.)))
        .child(
            div()
                .name()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.ink)
                .child(title.into()),
        )
        .child(
            div()
                .list()
                .max_w(px(320.))
                .text_center()
                .text_color(p.faint)
                .child(hint.into()),
        )
}
