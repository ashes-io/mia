//! mia's interface.

extern crate gpui_kit as gpui;

mod agents;
mod asking;
mod assets;
mod bot;
mod browser;
mod closeup;
mod colors;
mod composer;
mod controls;
mod conversation;
mod face;
mod host;
mod icon;
mod language;
mod link;
mod measure;
mod sign;
mod standing;
mod terminal;
mod theme;
mod thread;
mod views;
mod window;
mod work;

pub use agents::Agents;
pub use assets::{Assets, MONO, SANS};
pub use browser::{Browser, BrowserProgram, browser_setup};
pub use closeup::{Closeup, Earlier, Excerpt, News};
pub use colors::{Filled, Palette, Tone};
pub use controls::*;
pub use face::{BotFace, agent_tile, mark, project_tile, user_picture};
pub use host::Host;
pub use icon::Icon;
pub use language::{ActiveLanguage, Language, choose_language};
pub use measure::{Measures, Zoom, height, pt, radius};
pub use sign::{Sign, sign};
pub use terminal::{TerminalPane, TerminalPaneEvent, TerminalTheme};
pub use theme::{
    ActivePalette, ActiveZoom, HEADING, KeyboardRing, PLAIN, STRONG, Surfaces, TextSize,
    choose_appearance, choose_zoom,
};
pub use window::{Cause, Goal, MainWindow, Notices, Trouble, Warning};
pub use work::{Work, icon_tile, work_icon};

/// Prepares the component library and mia's look, both following the system until the user
/// chooses otherwise. Call it once, before opening a window.
pub fn init(cx: &mut gpui::App) {
    gpui_kit::init(cx);
    assets::init(cx);
    icon::init(cx);
    theme::init(cx);
    window::init(cx);
    terminal::init(cx);
    choose_language(None, cx);
}
