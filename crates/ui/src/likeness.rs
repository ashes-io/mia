//! Whose colours go with a picture of the user's own.

use gpui_kit::component::ThemeMode;
use image::{Rgb, RgbaImage};
use mia_domain::{Character, Picture};

use crate::{Palette, Tones};

/// How much of each side belongs to the ground, as a part of the whole.
const EDGE: u32 = 12;

/// From here on, a pixel counts as seen.
const OPAQUE: u8 = 128;

/// The character whose colour is nearest to what is behind whoever is in this picture. `None` if
/// it cannot be read. This takes a moment.
pub fn likeness(picture: &Picture) -> Option<Character> {
    let picture = image::load_from_memory(picture.content())
        .ok()?
        .into_rgba8();
    let palette = Palette::of(ThemeMode::Light);
    let grounds = Character::all().map(|character| {
        let banner = Tones::of(character, palette).banner;
        let parts = [banner.r, banner.g, banner.b].map(|part| (part * 255.).round() as u8);
        (character, Rgb(parts))
    });
    nearest(ground(&picture), grounds)
}

/// The mean colour along the upper edge and the upper half of the sides, where nobody stands.
fn ground(picture: &RgbaImage) -> Rgb<u8> {
    let side = picture.width();
    let edge = side.div_ceil(EDGE);
    let is_edge = |x, y| y < edge || y < side / 2 && (x < edge || x >= side - edge);
    let mean = |counts: &dyn Fn(u32, u32) -> bool| {
        let mut sums = [0_u64; 3];
        let mut count = 0;
        for (x, y, pixel) in picture.enumerate_pixels() {
            let [red, green, blue, alpha] = pixel.0;
            if alpha >= OPAQUE && counts(x, y) {
                for (sum, part) in sums.iter_mut().zip([red, green, blue]) {
                    *sum += u64::from(part);
                }
                count += 1;
            }
        }
        (count > 0).then(|| Rgb(sums.map(|sum| (sum / count) as u8)))
    };
    // Somebody cut out has no ground, and so their own colour stands for it.
    let found = mean(&is_edge).or_else(|| mean(&|_, _| true));
    found.unwrap_or(Rgb([u8::MAX; 3]))
}

/// The character whose colour is nearest to this one, as people see it.
fn nearest(
    colour: Rgb<u8>,
    grounds: impl IntoIterator<Item = (Character, Rgb<u8>)>,
) -> Option<Character> {
    let here = seen(colour);
    let distance = |colour| -> f32 {
        let there = seen(colour);
        here.iter().zip(there).map(|(a, b)| (a - b).powi(2)).sum()
    };
    let grounds = grounds.into_iter();
    let grounds = grounds.map(|(character, ground)| (character, distance(ground)));
    let nearest = grounds.min_by(|(_, a), (_, b)| a.total_cmp(b));
    nearest.map(|(character, _)| character)
}

/// A colour in Oklab, where equal distances look equally far.
fn seen(Rgb(parts): Rgb<u8>) -> [f32; 3] {
    let [red, green, blue] = parts.map(|part| {
        let part = f32::from(part) / 255.;
        match part {
            ..=0.04045 => part / 12.92,
            _ => ((part + 0.055) / 1.055).powf(2.4),
        }
    });
    let long = 0.412_221_46 * red + 0.536_332_55 * green + 0.051_445_995 * blue;
    let medium = 0.211_903_5 * red + 0.680_699_5 * green + 0.107_396_96 * blue;
    let short = 0.088_302_46 * red + 0.281_718_85 * green + 0.629_978_7 * blue;
    let [long, medium, short] = [long, medium, short].map(f32::cbrt);
    [
        0.210_454_26 * long + 0.793_617_8 * medium - 0.004_072_047 * short,
        1.977_998_5 * long - 2.428_592_2 * medium + 0.450_593_7 * short,
        0.025_904_037 * long + 0.782_771_77 * medium - 0.808_675_77 * short,
    ]
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageFormat, Rgba};
    use mia_domain::{Animal, Person};

    use super::*;

    const GREEN: Rgba<u8> = Rgba([120, 220, 180, 255]);
    const PLUM: Rgba<u8> = Rgba([60, 20, 60, 255]);

    /// Somebody in plum before a green wall.
    fn somebody() -> RgbaImage {
        RgbaImage::from_fn(400, 400, |x, y| {
            let is_somebody = y > 200 && x.abs_diff(200) < 100;
            if is_somebody { PLUM } else { GREEN }
        })
    }

    #[test]
    fn the_ground_is_what_is_behind_somebody() {
        let mut picture = somebody();
        assert_eq!(ground(&picture), Rgb([120, 220, 180]));
        // Of somebody cut out, there is only their own colour.
        for pixel in picture.pixels_mut().filter(|pixel| **pixel == GREEN) {
            *pixel = Rgba([0; 4]);
        }
        assert_eq!(ground(&picture), Rgb([60, 20, 60]));
        assert_eq!(ground(&RgbaImage::new(4, 4)), Rgb([255; 3]));
    }

    #[test]
    fn a_picture_gets_the_colours_of_whoever_looks_most_like_it() {
        let headphones = Character::Person(Person::Headphones);
        let cat = Character::Animal(Animal::Cat);
        let grounds = [
            (headphones, Rgb([120, 220, 180])),
            (cat, Rgb([250, 200, 210])),
        ];
        assert_eq!(nearest(Rgb([20, 120, 80]), grounds), Some(headphones));
        assert_eq!(nearest(Rgb([200, 60, 90]), grounds), Some(cat));
        assert_eq!(nearest(Rgb([0; 3]), []), None);

        let mut png = Vec::new();
        let written = somebody().write_to(&mut Cursor::new(&mut png), ImageFormat::Png);
        written.unwrap();
        assert!(likeness(&Picture::new(png).unwrap()).is_some());
        let damaged = Picture::new(b"\x89PNG\r\n\x1a\n and nothing".to_vec()).unwrap();
        assert_eq!(likeness(&damaged), None);
    }
}
