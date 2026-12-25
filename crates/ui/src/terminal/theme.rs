use std::iter;

use gpui_kit::{FontFallbacks, Pixels, Rgba, SharedString, component::ThemeMode, px};
use mia_terminal::Palette;

use crate::{Language, MONO};

/// How a terminal looks.
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalTheme {
    pub font_family: SharedString,
    /// For characters that take two cells.
    pub wide_fonts: FontFallbacks,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub palette: Palette,
    /// Behind selected text.
    pub selection: Rgba,
    /// Behind text that matches a search.
    pub found: Rgba,
}

impl TerminalTheme {
    /// The height of letters, in points, unless the user wants another.
    pub const FONT_SIZE: u32 = 12;

    pub fn of(mode: ThemeMode, language: Language) -> Self {
        let look = crate::Palette::of(mode);
        // Without it some emoji come from a font that has them in black and white.
        let emoji = iter::once("Noto Color Emoji".to_owned());
        let fonts = language.fallbacks();
        let wide_fonts = emoji.chain(fonts.fallback_list().iter().cloned());
        Self {
            font_family: MONO.into(),
            wide_fonts: FontFallbacks::from_fonts(wide_fonts.collect()),
            font_size: px(Self::FONT_SIZE as f32),
            line_height: px(18.),
            palette: match mode {
                ThemeMode::Light => Palette::light(),
                ThemeMode::Dark => Palette::dark(),
            },
            selection: look.pane.blend(look.blue.sign.alpha(0.3)),
            found: look.pane.blend(look.blue.sign.alpha(0.16)),
        }
    }

    /// The same with letters of this height, in pixels.
    pub fn sized(self, font_size: f32) -> Self {
        let font_size = px(font_size);
        Self {
            line_height: (font_size * 1.5).round(),
            font_size,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_terminal::Rgb;

    use super::*;

    #[test]
    fn a_terminal_is_ink_on_a_pane() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let look = crate::Palette::of(mode);
            let [pane, ink] = [look.pane, look.ink].map(|color| {
                let [r, g, b] = [color.r, color.g, color.b].map(|c| (c * 255.).round() as u8);
                Rgb { r, g, b }
            });
            let palette = TerminalTheme::of(mode, Language::EN).palette;
            assert_eq!((palette.background, palette.foreground), (pane, ink));
        }
    }
}
