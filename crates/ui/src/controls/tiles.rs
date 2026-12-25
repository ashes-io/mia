use std::rc::Rc;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};

use crate::{
    ActivePalette as _, KeyboardRing as _, STRONG, Surfaces as _, TextSize as _, pt, radius,
};

/// One of several cards, of which one is chosen. What is on it comes from the caller.
pub fn choice_card(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    is_chosen: bool,
    cx: &App,
) -> base::Button {
    let p = cx.palette();
    let card = base::Button::new(id)
        .accessibility_label(name)
        .aria_selected(is_chosen)
        .keyboard_ring(cx)
        .v_flex()
        .items_start()
        .justify_center()
        .min_w_0()
        .h(pt(48.))
        .px(pt(12.))
        .card(cx)
        .border_1();
    match is_chosen {
        true => card.border_color(p.blue.sign),
        false => card
            .border_color(transparent_black())
            .hover(|card| card.bg(p.card.blend(p.hover))),
    }
}

/// One of several things to choose from, with a line that explains it.
pub struct Tile {
    /// It stands above the words.
    pub picture: Option<AnyElement>,
    pub title: SharedString,
    pub detail: SharedString,
}

/// Things to choose from, side by side in so many columns. For a word or two each, use `choice`.
/// `on_choose` is told which one the user wants.
pub fn tiles(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    tiles: impl IntoIterator<Item = Tile>,
    chosen: Option<usize>,
    columns: u16,
    on_choose: impl Fn(usize, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::RadioGroup {
    let p = cx.palette();
    let on_choose = Rc::new(on_choose);
    let tiles = tiles.into_iter().enumerate().map(|(nth, tile)| {
        let on_choose = on_choose.clone();
        let is_chosen = chosen == Some(nth);
        base::Radio::new(nth)
            .accessibility_label(format!("{}, {}", tile.title, tile.detail))
            .checked(is_chosen)
            .on_change(move |_, _, window, cx| on_choose(nth, window, cx))
            .keyboard_ring(cx)
            .v_flex()
            .min_w_0()
            .gap(pt(6.))
            .px(pt(8.))
            .py(pt(6.))
            .rounded(radius::CONTROL)
            .border_1()
            .cursor_pointer()
            .map(|it| match is_chosen {
                true => it.bg(p.quiet).border_color(p.blue.sign),
                false => {
                    (it.bg(p.well).border_color(transparent_black())).hover(|it| it.bg(p.quiet))
                }
            })
            .children(tile.picture)
            .child(
                div()
                    .v_flex()
                    .w_full()
                    .min_w_0()
                    .gap(pt(2.))
                    .child(
                        div()
                            .list()
                            .font_weight(STRONG)
                            .text_color(p.ink)
                            .child(tile.title),
                    )
                    .child(div().label().text_color(p.soft).child(tile.detail)),
            )
    });
    base::RadioGroup::new(id)
        .aria_label(name)
        .w_full()
        .grid()
        .grid_cols(columns)
        .gap(pt(6.))
        .children(tiles)
}
