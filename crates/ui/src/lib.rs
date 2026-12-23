//! mia's interface.

extern crate gpui_kit as gpui;

mod assets;
mod controls;
mod face;
mod language;
mod theme;
mod workbench;

pub use assets::{Assets, MONO, SANS};
pub use controls::*;
pub use face::{BotFace, Eyes, mark};
pub use language::{ActiveLanguage, Language, choose_language};
pub use theme::{ActivePalette, KeyboardRing, Palette, TextSize, choose_appearance};
pub use workbench::Workbench;

/// Prepares the component library and mia's look, both following the system until the user
/// chooses otherwise. Call it once, before opening a window.
pub fn init(cx: &mut gpui::App) {
    gpui_kit::init(cx);
    assets::init(cx);
    theme::init(cx);
    choose_language(None, cx);
}
