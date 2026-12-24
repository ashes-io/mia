//! The pictures of everybody who is no bot: mia's mark, the tiles of agents and the user.

use gpui_kit::{prelude::*, *};
use mia_domain::{AgentTile, PictureId};

use crate::{
    ActivePalette as _, HEADING, STRONG,
    colors::{MARK, agent_color},
    portrait::own_picture,
};

/// mia's own mark: an m of two arches that overlap.
pub fn mark(size: Rems) -> Div {
    let [left, right, both] = MARK;
    div()
        .flex_none()
        .relative()
        .size(size)
        .child(layer("mark/left.svg", size, left))
        .child(layer("mark/right.svg", size, right))
        .child(layer("mark/both.svg", size, both))
}

/// The letter of an agent on its colour.
pub fn agent_tile(tile: AgentTile, size: Rems) -> Div {
    centered(tile.letter.to_string(), size * 0.6, size)
        .rounded(size * 0.28)
        .bg(agent_color(tile.color))
        .text_color(white())
        .font_weight(HEADING)
}

/// The user: their picture or, if there is none, the first letter of the name they have chosen.
pub fn user_picture(name: &str, picture: Option<PictureId>, size: Rems, cx: &App) -> Div {
    let p = cx.palette();
    let initial = name.trim().chars().take(1).flat_map(char::to_uppercase);
    let initial: String = initial.collect();
    let letter = move || {
        centered(initial.clone(), size * 0.46, size)
            .rounded(size / 2.)
            .bg(p.card)
            .text_color(p.ink)
            .font_weight(STRONG)
    };
    let Some(id) = picture else { return letter() };
    // It may be gone.
    let picture = own_picture(id, size).rounded(size / 2.);
    let picture = picture.with_fallback(move || letter().into_any_element());
    div().flex_none().size(size).child(picture)
}

fn centered(letter: String, height: Rems, size: Rems) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .line_height(relative(1.))
        .text_size(height)
        .child(letter)
}

fn layer(drawing: &'static str, size: Rems, color: impl Into<Hsla>) -> Svg {
    svg()
        .absolute()
        .top_0()
        .left_0()
        .size(size)
        .path(drawing)
        .text_color(color)
}
