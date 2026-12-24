//! Pictures that the user shows an agent.

use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};
use mia_domain::Picture;

/// A chart with bars, as somebody takes it from the screen. Each number makes another one.
pub fn chart(number: u32, width: u32, height: u32) -> Picture {
    let colors = [[47, 107, 255], [18, 160, 110], [232, 112, 58]];
    let color = colors[number as usize % colors.len()];
    let (bar, bars) = (width / 12, 10);
    let image = RgbImage::from_fn(width, height, |x, y| {
        let nth = (x / bar).saturating_sub(1);
        let is_gap = x % bar < bar / 4;
        let top = (nth * 37 + number * 23) % 60 + 15;
        let is_bar = x >= bar && nth < bars && !is_gap && y * 100 / height > top;
        match (y * 100 / height, is_bar) {
            (0..8, _) => Rgb([228, 230, 235]),
            (8..90, true) => Rgb(color),
            _ => Rgb([250, 250, 252]),
        }
    });
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .expect("a picture can be written");
    Picture::new(png).expect("it is small")
}
