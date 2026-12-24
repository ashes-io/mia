use gpui_kit::{component::StyledExt as _, *};

use super::spoken;
use crate::{ActivePalette as _, TextSize as _, pt};

/// What a view shows when it has nothing to show: what is the case, and what the user could do
/// about it. A button can be added as a child.
pub fn empty_state(title: impl Into<SharedString>, hint: impl Into<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .v_flex()
        .items_center()
        .justify_center()
        .gap(pt(4.))
        .p(pt(20.))
        .child(spoken(title).title().text_center().text_color(p.ink))
        .child(
            spoken(hint)
                .list()
                .max_w(pt(284.))
                .text_center()
                .text_color(p.soft),
        )
}
