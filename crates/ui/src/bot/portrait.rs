use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Eyes, Face};

use crate::{ActivePalette as _, BotFace, face::hue_color};

/// The face of a bot, large, before a wall in its own colour. What belongs to it goes below.
pub fn portrait(face: Face, eyes: Eyes, cx: &App) -> Div {
    let p = cx.palette();
    let wall = p.panel.blend(hue_color(face.hue).alpha(0.22));
    div()
        .v_flex()
        .items_center()
        .gap(px(14.))
        .pt(px(28.))
        .pb(px(14.))
        .rounded(px(12.))
        .bg(wall)
        .child(BotFace::new("portrait", face, eyes, px(112.)))
}
