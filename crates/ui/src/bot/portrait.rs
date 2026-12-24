use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Face, Presence};

use crate::{ActivePalette as _, BotFace, Surfaces as _, pt};

/// The face of a bot, large. What belongs to it goes below.
pub fn portrait(face: Face, presence: Presence, cx: &App) -> Div {
    let well = cx.palette().well;
    div()
        .v_flex()
        .items_center()
        .gap(pt(10.))
        .pt(pt(16.))
        .pb(pt(10.))
        .well(cx)
        .child(BotFace::new("portrait", face, presence, pt(72.)).on(well))
}
