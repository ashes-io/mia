//! mia's interface.

extern crate gpui_kit as gpui;

mod agents;
mod asking;
mod assets;
mod bot;
mod browser;
mod closeup;
mod composer;
mod controls;
mod conversation;
mod face;
mod host;
mod language;
mod link;
mod standing;
mod terminal;
mod theme;
mod thread;
mod views;
mod window;

pub use agents::Agents;
pub use assets::{Assets, MONO, SANS};
pub use browser::{Browser, BrowserProgram, browser_setup};
pub use closeup::{Closeup, Earlier, Excerpt, News};
pub use controls::*;
pub use face::{BotFace, mark};
pub use host::Host;
pub use language::{ActiveLanguage, Language, choose_language};
pub use terminal::{TerminalPane, TerminalPaneEvent, TerminalTheme};
pub use theme::{ActivePalette, KeyboardRing, Palette, TextSize, choose_appearance};
pub use window::{Cause, Goal, MainWindow, Notices, Trouble, Warning};

/// Prepares the component library and mia's look, both following the system until the user
/// chooses otherwise. Call it once, before opening a window.
pub fn init(cx: &mut gpui::App) {
    gpui_kit::init(cx);
    assets::init(cx);
    theme::init(cx);
    window::init(cx);
    terminal::init(cx);
    choose_language(None, cx);
}
