//! Says why the last thing the user wanted was not done.

use gpui_kit::{assets::IconName, component::StyledExt as _, prelude::*, *};

use super::desk::Desk;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, icon_button, spoken,
};

/// Floats above the lower edge until the user has taken notice.
pub fn refusal(desk: &Entity<Desk>, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let p = cx.palette();
    let reason = l.refused(desk.read(cx).refused()?);
    let desk = desk.clone();
    Some(
        div()
            .absolute()
            .bottom(px(48.))
            .left_0()
            .right_0()
            .px(px(16.))
            .flex()
            .justify_center()
            .child(
                div()
                    .id("refusal")
                    .role(Role::Alert)
                    .occlude()
                    .h_flex()
                    .max_w(px(560.))
                    .gap(px(8.))
                    .pl(px(14.))
                    .pr(px(6.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.raised)
                    .shadow_lg()
                    .list()
                    .child(spoken(l.not_done(&reason)).min_w_0())
                    .child(
                        icon_button("close", IconName::X, l.pick("Close", "关闭"))
                            .flex_none()
                            .on_click(move |_, _, cx| desk.update(cx, Desk::take_notice)),
                    ),
            ),
    )
}

impl Language {
    fn not_done(self, reason: &str) -> SharedString {
        match self {
            Self::English => format!("That was not done: {reason}"),
            Self::Chinese => format!("没有做成：{reason}"),
        }
        .into()
    }
}
