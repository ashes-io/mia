use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color, NamedColor},
};
use serde::{Deserialize, Serialize};

pub use alacritty_terminal::vte::ansi::Rgb;

/// The contrast that text needs at least.
const READABLE: f64 = 4.5;

/// The colours a program gets when it does not choose its own.
/// It can also ask for them, for example to find out whether the background is dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    /// Black, red, green, yellow, blue, magenta, cyan and white, then their bright versions.
    pub ansi: [Rgb; 16],
}

impl Palette {
    /// Red leans towards crimson, away from the orange red that means "needs you" in mia.
    pub const fn dark() -> Self {
        #[rustfmt::skip]
        let ansi = [
            0x363940, 0xff7d9a, 0x4ade95, 0xffc53d, 0x7aa5ff, 0xb79cff, 0x5ad1ee, 0xc9ccd3,
            0x8a8f9a, 0xff9db3, 0x7be9b2, 0xffd675, 0xa1bfff, 0xcdb8ff, 0x8be0f4, 0xf4f5f7,
        ];
        Self::new(0xf4f5f7, 0x121315, ansi)
    }

    /// "White" is dark here, because programs print it straight onto the background.
    pub const fn light() -> Self {
        #[rustfmt::skip]
        let ansi = [
            0x16181d, 0xc9184a, 0x077845, 0x855600, 0x1d5cf0, 0x7038f0, 0x0a7390, 0x4a4f5a,
            0x626875, 0xb8154a, 0x0a6b40, 0x774d00, 0x1a50d2, 0x6430da, 0x0a6880, 0x2f333c,
        ];
        Self::new(0x16181d, 0xf6f7f9, ansi)
    }

    const fn new(foreground: u32, background: u32, ansi: [u32; 16]) -> Self {
        let mut colours = [hex(0); 16];
        let mut index = 0;
        while index < 16 {
            colours[index] = hex(ansi[index]);
            index += 1;
        }
        let foreground = hex(foreground);
        Self {
            foreground,
            background: hex(background),
            cursor: foreground,
            ansi: colours,
        }
    }

    /// The colour a program means by `color`, given the entries it has redefined.
    pub(crate) fn resolve(&self, color: Color, redefined: &Colors) -> Rgb {
        match color {
            Color::Spec(rgb) => rgb,
            Color::Indexed(index) => self.entry(index.into(), redefined),
            Color::Named(name) => self.entry(name as usize, redefined),
        }
    }

    /// `foreground`, or the theme's own text or background colour if that is needed to read it.
    /// Programs pair colours freely, and not every pair suits every theme.
    pub(crate) fn readable(&self, foreground: Rgb, background: Rgb) -> Rgb {
        let contrast = |color: Rgb| color.contrast(background);
        if contrast(foreground) >= READABLE {
            foreground
        } else if contrast(self.foreground) > contrast(self.background) {
            self.foreground
        } else {
            self.background
        }
    }

    /// One entry of the emulator's colour table: the 256 colours, then the named ones.
    pub(crate) fn entry(&self, index: usize, redefined: &Colors) -> Rgb {
        const FOREGROUND: usize = NamedColor::Foreground as usize;
        const BACKGROUND: usize = NamedColor::Background as usize;
        const CURSOR: usize = NamedColor::Cursor as usize;
        const DIM_BLACK: usize = NamedColor::DimBlack as usize;
        const DIM_WHITE: usize = NamedColor::DimWhite as usize;
        const DIM_FOREGROUND: usize = NamedColor::DimForeground as usize;

        if let Some(rgb) = redefined[index] {
            return rgb;
        }
        match index {
            0..16 => self.ansi[index],
            16..232 => {
                let level = |step| if step == 0 { 0 } else { 55 + step as u8 * 40 };
                let index = index - 16;
                Rgb {
                    r: level(index / 36),
                    g: level(index / 6 % 6),
                    b: level(index % 6),
                }
            }
            232..256 => {
                let grey = 8 + (index - 232) as u8 * 10;
                Rgb {
                    r: grey,
                    g: grey,
                    b: grey,
                }
            }
            FOREGROUND => self.foreground,
            BACKGROUND => self.background,
            CURSOR => self.cursor,
            DIM_BLACK..=DIM_WHITE => dim(self.ansi[index - DIM_BLACK], self.background),
            DIM_FOREGROUND => dim(self.foreground, self.background),
            _ => self.foreground,
        }
    }
}

/// Faint text: two parts of its colour and one part of what is behind it.
pub(crate) fn dim(color: Rgb, behind: Rgb) -> Rgb {
    let mix = |a: u8, b: u8| ((u16::from(a) * 2 + u16::from(b)) / 3) as u8;
    Rgb {
        r: mix(color.r, behind.r),
        g: mix(color.g, behind.g),
        b: mix(color.b, behind.b),
    }
}

const fn hex(rgb: u32) -> Rgb {
    let [_, r, g, b] = rgb.to_be_bytes();
    Rgb { r, g, b }
}
