use alacritty_terminal::{
    term::color::Colors,
    vte::ansi::{Color, NamedColor},
};

pub use alacritty_terminal::vte::ansi::Rgb;

/// The contrast that text needs at least.
const READABLE: f64 = 4.5;

/// The colours a program gets when it does not choose its own.
/// It can also ask for them, for example to find out whether the background is dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
            0x2b3530, 0xea86a3, 0x74c79c, 0xddb266, 0x82aeea, 0xc79bdc, 0x6cc3ce, 0xc3ccc6,
            0x7f8d85, 0xf5a5bb, 0x98ddb8, 0xefcb8a, 0xa8c8f5, 0xdbb8ea, 0x96dae2, 0xf4f8f5,
        ];
        Self::new(0xe3e9e5, 0x141a17, ansi)
    }

    /// "White" is dark here, because programs print it straight onto the background.
    pub const fn light() -> Self {
        #[rustfmt::skip]
        let ansi = [
            0x17201b, 0xa62b5b, 0x23794f, 0x865a00, 0x2b62b0, 0x87469e, 0x126d7c, 0x55625a,
            0x66736b, 0xb53f6c, 0x2a7f55, 0x8f6200, 0x3569ba, 0x9450ac, 0x187686, 0x2f3a34,
        ];
        Self::new(0x17201b, 0xfafbfa, ansi)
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
