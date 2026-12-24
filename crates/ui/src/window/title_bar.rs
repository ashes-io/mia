//! The top of the window: search, look, news and settings. The window is moved by it.

use gpui_kit::{
    Anchor,
    assets::IconName,
    base,
    component::{
        Icon, Selectable as _, StyledExt as _, ThemeMode, TitleBar,
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};

use super::{
    desk::{Desk, Page, Place},
    leaving,
    news::news,
    palette,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, MONO, TextSize as _,
    icon_button, mark, spoken,
};

/// Below this width only the search field and the buttons remain.
const TIGHT: Pixels = px(620.);

pub fn title_bar(desk: &Entity<Desk>, window: &Window, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let p = cx.palette();
    let room = window.viewport_size().width;
    let tight = room < TIGHT;
    let in_settings = desk.read(cx).place() == Place::Page(Page::Settings);
    let settings = {
        let desk = desk.clone();
        icon_button("settings", IconName::Settings2, l.page(Page::Settings))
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
        .h(px(44.))
        .pl(px(20.))
        .bg(p.canvas)
        .child(
            div()
                .h_flex()
                .flex_1()
                .gap(px(10.))
                .pr(px(10.))
                .child(mark(px(24.), cx))
                .children((!tight).then(|| {
                    spoken("mia")
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                })),
        )
        .child(search_field(desk, room, cx))
        .child(
            div()
                .h_flex()
                .flex_1()
                .justify_end()
                .gap(px(4.))
                .pl(px(10.))
                .pr(px(14.))
                .child(look_menu(desk, cx))
                .child(news(desk, cx))
                .child(settings),
        )
}

/// Looks like a field, and opens the palette that has the real one.
fn search_field(desk: &Entity<Desk>, room: Pixels, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    let words = palette::hint(cx.language());
    let desk = desk.clone();
    base::Button::new("search")
        .accessibility_label(words)
        .on_click(move |_, window, cx| palette::open(&desk, window, cx))
        .keyboard_ring(cx)
        // The bar does not shrink what is in it. This leaves enough for the buttons of mia and,
        // where mia draws them, those of the window.
        .w((room - px(330.)).clamp(px(96.), px(420.)))
        .h(px(28.))
        .px(px(10.))
        .gap(px(8.))
        .rounded(px(8.))
        .bg(p.raised)
        .border_1()
        .border_color(p.line)
        .list()
        .text_color(p.faint)
        .hover(|field| field.bg(p.hovered(p.raised)))
        .child(Icon::new(IconName::Search).size(px(14.)).flex_none())
        .child(div().flex_1().min_w_0().truncate().text_left().child(words))
        .children(
            (room >= TIGHT).then(|| div().flex_none().font_family(MONO).label().child("Ctrl K")),
        )
}

fn look_menu(desk: &Entity<Desk>, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let name = l.pick("Theme and language", "主题和语言");
    let desk = desk.clone();
    icon_button("look", IconName::SunMoon, name).dropdown_menu_with_anchor(
        Anchor::TopRight,
        move |menu, _, cx| {
            let l = cx.language();
            let state = desk.read(cx);
            let (appearance, language) = (state.appearance(), state.language());
            let mut menu = menu.min_w(px(160.)).label(l.pick("Theme", "主题"));
            for (name, mode) in [
                (l.pick("Like the system", "跟随系统"), None),
                (l.pick("Light", "浅色"), Some(ThemeMode::Light)),
                (l.pick("Dark", "深色"), Some(ThemeMode::Dark)),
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
            menu = menu.separator().label(l.pick("Language", "语言"));
            for (name, choice) in [
                (l.pick("Like the system", "跟随系统"), None),
                ("English", Some(Language::English)),
                ("简体中文", Some(Language::Chinese)),
            ] {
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
