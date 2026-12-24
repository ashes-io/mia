//! The top of the window: search, look, news and settings. The window is moved by it.

use std::iter;

use gpui_kit::{
    Anchor, base,
    component::{
        Selectable as _, StyledExt as _, ThemeMode, TitleBar,
        menu::{DropdownMenu as _, PopupMenuItem},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};

use super::{
    desk::{Desk, Page, Place},
    keys::Shortcut,
    leaving,
    news::news,
    palette,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Icon, KeyboardRing as _, Language, MONO,
    Measures as _, TextSize as _, height, icon_button, mark, pt, radius, spoken,
};

/// Below this width only the search field and the buttons remain.
const TIGHT: f32 = 620.;

pub fn title_bar(desk: &Entity<Desk>, window: &Window, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let p = cx.palette();
    let debugged = debugged(&**desk.read(cx).host(), cx);
    let taken = if debugged.is_some() { 90. } else { 0. };
    let room = cx.points(window.viewport_size().width) - taken;
    let tight = room < TIGHT;
    let in_settings = desk.read(cx).place() == Place::Page(Page::Settings);
    let settings = {
        let desk = desk.clone();
        icon_button(
            "settings",
            Icon::Settings.when_on(in_settings),
            l.page(Page::Settings),
        )
        .selected(in_settings)
        .on_click(move |_, _, cx| {
            let place = match in_settings {
                true => Place::Inbox,
                false => Place::Page(Page::Settings),
            };
            desk.update(cx, |desk, cx| desk.go(place, cx));
        })
    };
    let closing = desk.clone();
    TitleBar::new()
        .on_close_window(move |_, window, cx| {
            if leaving::may_close(&closing, window, cx) {
                window.remove_window();
            }
        })
        .h(height::BAR)
        .pl(pt(16.))
        .bg(p.ground)
        .child(
            div()
                .h_flex()
                .flex_1()
                .gap(pt(8.))
                .pr(pt(8.))
                .child(mark(pt(20.)))
                .children((!tight).then(|| spoken("mia").title()))
                .children(debugged),
        )
        .child(search_field(desk, room, cx))
        .child(
            div()
                .h_flex()
                .flex_1()
                .justify_end()
                .gap(pt(4.))
                .pl(pt(8.))
                .pr(pt(12.))
                .child(look_menu(desk, cx))
                .child(news(desk, cx))
                .child(settings),
        )
}

/// Says that other programs see and use this window too.
pub fn debugged(host: &dyn Host, cx: &App) -> Option<impl IntoElement + use<>> {
    let l = cx.language();
    let p = cx.palette();
    host.is_debugged().then(|| {
        div()
            .id("debugged")
            .h_flex()
            .flex_none()
            .h(height::SMALL)
            .px(pt(8.))
            .rounded(radius::CONTROL)
            .bg(p.quiet)
            .label()
            .tooltip(move |window, cx| Tooltip::new(l.debugging_lets_others_in()).build(window, cx))
            .child(spoken(l.debugging()))
    })
}

/// Looks like a field, and opens the palette that has the real one.
fn search_field(desk: &Entity<Desk>, room: f32, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    let words = palette::hint(cx.language());
    let keys = desk.read(cx).keys(Shortcut::Search);
    let keys = keys.first().filter(|_| room >= TIGHT);
    let keys = keys.map(|keys| {
        div()
            .flex_none()
            .font_family(MONO)
            .label()
            .child(keys.to_string())
    });
    let desk = desk.clone();
    base::Button::new("search")
        .accessibility_label(words)
        .on_click(move |_, window, cx| palette::open(&desk, window, cx))
        .keyboard_ring(cx)
        // The bar does not shrink what is in it. This leaves enough for the buttons of mia and,
        // where mia draws them, those of the window.
        .w(pt((room - 272.).clamp(80., 380.)))
        .h(height::SMALL)
        .px(pt(8.))
        .gap(pt(6.))
        .rounded(radius::CONTROL)
        .bg(p.tile)
        .detail()
        .text_color(p.faint)
        .hover(|field| field.bg(p.pressed))
        .child(Icon::Search.regular().flex_none())
        .child(div().flex_1().min_w_0().truncate().text_left().child(words))
        .children(keys)
}

fn look_menu(desk: &Entity<Desk>, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let name = l.look();
    let desk = desk.clone();
    icon_button("look", Icon::Appearance, name).dropdown_menu_with_anchor(
        Anchor::TopRight,
        move |menu, _, cx| {
            let l = cx.language();
            let state = desk.read(cx);
            let (appearance, language) = (state.appearance(), state.language());
            let mut menu = menu.min_w(cx.pixels(pt(140.))).label(l.theme());
            for (name, mode) in [
                (l.like_the_system(), None),
                (l.theme_light(), Some(ThemeMode::Light)),
                (l.theme_dark(), Some(ThemeMode::Dark)),
            ] {
                let desk = desk.clone();
                menu = menu.item(
                    PopupMenuItem::new(name)
                        .checked(appearance == mode)
                        .on_click(move |_, _, cx| {
                            desk.update(cx, |desk, cx| desk.set_appearance(mode, cx))
                        }),
                );
            }
            menu = menu.separator().label(l.language());
            let languages = Language::ALL.map(|it| (it.language_name(), Some(it)));
            for (name, choice) in iter::once((l.like_the_system(), None)).chain(languages) {
                let desk = desk.clone();
                menu = menu.item(
                    PopupMenuItem::new(name)
                        .checked(language == choice)
                        .on_click(move |_, _, cx| {
                            desk.update(cx, |desk, cx| desk.set_language(choice, cx))
                        }),
                );
            }
            menu
        },
    )
}
