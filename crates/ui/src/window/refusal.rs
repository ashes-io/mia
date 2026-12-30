//! Says why the last thing the user wanted was not done.

use gpui_kit::{component::StyledExt as _, prelude::*, *};

use super::desk::Desk;
use crate::{ActiveLanguage as _, Icon, Surfaces as _, TextSize as _, icon_button, pt, spoken};

/// Stands in a small notice at the lower edge until the user has taken notice.
pub fn refusal(desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let reason = l.refused(desk.read(cx).refused()?);
    let desk = desk.clone();
    Some(
        div().w_full().px(pt(12.)).flex().justify_center().child(
            div()
                .id("refusal")
                .role(Role::Alert)
                .test_support()
                .h_flex()
                .min_w_0()
                .max_w(pt(560.))
                .gap(pt(6.))
                .pl(pt(12.))
                .pr(pt(6.))
                .py(pt(4.))
                .card(cx)
                .list()
                .child(spoken(l.not_done(&reason)).min_w_0())
                .child(
                    icon_button("close", Icon::Close.regular(), l.close())
                        .flex_none()
                        .on_click(move |_, _, cx| desk.update(cx, Desk::take_notice)),
                ),
        ),
    )
}
