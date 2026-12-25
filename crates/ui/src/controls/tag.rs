use gpui_kit::{component::StyledExt as _, *};

use crate::{ActivePalette as _, HEADING, Icon, STRONG, TextSize as _, pt, radius};

/// Says in a word what somebody or something is.
pub fn tag(word: impl Into<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .h_flex()
        .flex_none()
        .h(pt(16.))
        .px(pt(5.))
        .rounded(pt(4.))
        .bg(p.quiet)
        .label()
        .font_weight(STRONG)
        .text_color(p.soft)
        .child(word.into())
}

/// Something that a line speaks of and leads to, such as an item, a worker or a branch, with its
/// sign, tile or icon before it.
pub fn pill(picture: impl IntoElement, words: impl Into<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .h_flex()
        .max_w_full()
        .h(pt(22.))
        .gap(pt(6.))
        .pl(pt(7.))
        .pr(pt(9.))
        .rounded(radius::CONTROL)
        .bg(p.quiet)
        .detail()
        .text_color(p.ink)
        .child(div().flex_none().child(picture))
        .child(div().truncate().child(words.into()))
}

/// One small thing that was done, as in "Read 2 files".
pub fn work_tag(icon: Icon, words: impl Into<SharedString>, cx: &App) -> Div {
    let soft = cx.palette().soft;
    pill(icon.regular().text_color(soft), words, cx).text_color(soft)
}

/// How many things wait for the user. From a hundred on it no longer counts.
pub fn count_badge(count: usize, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(pt(14.))
        .min_w(pt(14.))
        .px(pt(3.))
        .rounded(pt(7.))
        .bg(p.waits.ground)
        .text_color(p.waits.on)
        .text_size(pt(9.5))
        .line_height(pt(14.))
        .font_weight(HEADING)
        .tabular()
        .child(match count {
            ..100 => count.to_string(),
            _ => "99+".into(),
        })
}
