//! mia's interface.

extern crate gpui_kit as gpui;

mod agents;
mod album;
mod asking;
mod assets;
mod bot;
mod browser;
mod called;
mod closeup;
mod colors;
mod completion;
mod composer;
mod controls;
mod conversation;
mod declared;
mod host;
mod icon;
mod language;
mod likeness;
mod link;
mod measure;
mod mission;
mod photograph;
mod picture;
mod portrait;
pub mod room;
mod service_files;
mod setup;
mod sign;
mod standing;
mod team;
mod terminal;
mod theme;
mod views;
mod window;
mod words_field;
mod work;

pub use agents::Agents;
pub use assets::{Assets, MONO, SANS};
pub use browser::{
    Browser, BrowserProgram, BrowserView, Note, PageCanvas, TellFetched, Web, browser_setup,
};
pub use called::{Called, Drawn};
pub use closeup::{Closeup, Earlier, Excerpt, News};
pub use colors::{Filled, Palette, Tone};
pub use controls::*;
pub use host::{Host, TellReview};
pub use icon::Icon;
pub(crate) use language::live_menu;
pub use language::{ActiveLanguage, Language, choose_language};
pub use measure::{Measures, Zoom, height, pt, radius};
pub use photograph::{NoPicture, read_picture};
pub use picture::{agent_tile, mark, user_picture};
pub use portrait::{Banner, Stands, Tones, banner_pill, bust, find_pictures, portrait};
pub use sign::{Sign, sign};
pub use terminal::{TerminalPane, TerminalPaneEvent, TerminalTheme};
pub use theme::{
    ActivePalette, ActiveZoom, HEADING, KeyboardRing, PLAIN, STRONG, Surfaces, TextSize,
    choose_appearance, choose_zoom,
};
pub use window::{Away, MainWindow, Page, Warning};
pub use work::work_icon;

/// Prepares the component library and mia's look, both following the system until the user
/// chooses otherwise. Call it once, before opening a window.
pub fn init(cx: &mut gpui::App) {
    gpui_kit::init(cx);
    assets::init(cx);
    icon::init(cx);
    theme::init(cx);
    window::init(cx);
    terminal::init(cx);
    browser::init(cx);
    views::init(cx);
    choose_language(None, cx);
}
