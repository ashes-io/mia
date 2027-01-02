use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::Progress;

use crate::{ActivePalette as _, Sign, pt, sign::sign_color};

/// A part for each item of a mission, in the colours of the signs.
pub fn progress_bar(progress: Progress, cx: &App) -> Div {
    /// With more items than this the gaps would leave nothing of the parts.
    const APART: usize = 30;

    let p = cx.palette();
    let gap = if progress.all > APART { 0. } else { 3. };
    let parts = (0..progress.all).map(move |nth| {
        let color = match nth {
            nth if nth < progress.done => sign_color(Sign::Done, p),
            nth if nth < progress.done + progress.begun => sign_color(Sign::AtWork, p),
            _ => p.track,
        };
        div()
            .flex_1()
            .h_full()
            .bg(color)
            .when(gap > 0., |it| it.rounded(pt(2.)))
    });
    div()
        .h_flex()
        .flex_1()
        .min_w_0()
        .h(pt(4.))
        .gap(pt(gap))
        .rounded(pt(2.))
        .overflow_hidden()
        .children(parts)
}
