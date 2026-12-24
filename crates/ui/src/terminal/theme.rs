use gpui_kit::{Pixels, Rgba, SharedString, component::ThemeMode, px};
use mia_terminal::Palette;

use crate::MONO;

/// How a terminal looks.
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalTheme {
    /// Characters it lacks, such as Chinese, come from the system's fonts.
    pub font_family: SharedString,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub palette: Palette,
    /// Behind selected text.
    pub selection: Rgba,
    /// Behind text that matches a search.
    pub found: Rgba,
}

impl TerminalTheme {
    /// The height of letters, in pixels, unless the user wants another.
    pub const FONT_SIZE: u32 = 13;

    pub fn of(mode: ThemeMode) -> Self {
        let look = crate::Palette::of(mode);
        Self {
            font_family: MONO.into(),
            font_size: px(Self::FONT_SIZE as f32),
            line_height: px(21.),
            palette: match mode {
                ThemeMode::Light => Palette::light(),
                ThemeMode::Dark => Palette::dark(),
            },
            selection: look.panel.blend(look.jade.alpha(0.3)),
            found: look.panel.blend(look.jade.alpha(0.16)),
        }
    }

    /// The same with letters of this height, in pixels.
    pub fn sized(self, font_size: u32) -> Self {
        let font_size = px(font_size as f32);
        Self {
            line_height: (font_size * (21. / 13.)).round(),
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
    fn a_terminal_is_ink_on_a_panel() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let look = crate::Palette::of(mode);
            let [panel, ink] = [look.panel, look.ink].map(|color| {
                let [r, g, b] = [color.r, color.g, color.b].map(|c| (c * 255.).round() as u8);
                Rgb { r, g, b }
            });
            let palette = TerminalTheme::of(mode).palette;
            assert_eq!((palette.background, palette.foreground), (panel, ink));
        }
    }
}
