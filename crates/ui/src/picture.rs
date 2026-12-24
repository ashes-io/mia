//! The pictures of everybody who is no bot: mia's mark, the tiles of agents and the user.

use std::{future::Future, sync::Arc};

use gpui_kit::{prelude::*, *};
use mia_domain::{AgentTile, PictureId};

use crate::{
    ActivePalette as _, HEADING, Measures as _, STRONG, colors::agent_color, portrait::own_picture,
};

pub(crate) type Drawn = std::result::Result<Arc<RenderImage>, ImageCacheError>;

/// A picture that is made once for each number of pixels it takes on the screen, and is drawn as
/// it is: the graphics card would skip pixels of one that is much too large.
pub(crate) fn sharp<A: Asset<Output = Drawn>>(
    size: Rems,
    of: impl Fn(u32) -> A::Source + 'static,
) -> Img {
    let picture = move |window: &mut Window, cx: &mut App| {
        let side = f32::from(cx.pixels(size)) * window.scale_factor();
        window.use_asset::<A>(&of(side.round().max(1.) as u32), cx)
    };
    img(picture).flex_none().size(size)
}

/// mia's own mark: three pieces that interlock to a hexagon.
pub fn mark(size: Rems) -> Img {
    sharp::<Mark>(size, |side| side)
}

struct Mark;

impl Asset for Mark {
    type Source = u32;
    type Output = Drawn;

    fn load(side: u32, cx: &mut App) -> impl Future<Output = Drawn> + Send + 'static {
        let renderer = cx.svg_renderer();
        async move {
            let mark = renderer.parse_svg(include_bytes!("../assets/mark.svg"))?;
            let side = DevicePixels(side as i32);
            Ok(renderer.render_parsed(&mark, SvgSize::ExactSize(size(side, side)))?)
        }
    }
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
