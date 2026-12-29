//! What the window looks like, as the screen has it.

#[cfg(unix)]
use std::error::Error;
#[cfg(any(unix, test))]
use std::io::Cursor;

#[cfg(any(unix, test))]
use gpui_kit::{Bounds, Pixels};
#[cfg(any(unix, test))]
use image::{ImageFormat, RgbImage, imageops};
#[cfg(unix)]
use x11rb::{
    connection::Connection as _,
    protocol::xproto::{ConnectionExt as _, ImageFormat as Layout},
};

/// Reads a window from the X server. Where nothing puts the windows of the screen together, what
/// lies before it is in the picture too.
#[cfg(unix)]
pub fn take(display: &str, window: u32) -> Result<RgbImage, Box<dyn Error + Send + Sync>> {
    let (server, _) = x11rb::connect(Some(display))?;
    let size = server.get_geometry(window)?.reply()?;
    let (width, height) = (size.width, size.height);
    let picture = server
        .get_image(Layout::Z_PIXMAP, window, 0, 0, width, height, !0)?
        .reply()?;
    // The screens of today have blue, green, red and one more byte for each pixel.
    let order = server.setup().image_byte_order;
    if !matches!(picture.depth, 24 | 32) || order != x11rb::protocol::xproto::ImageOrder::LSB_FIRST
    {
        return Err("the screen has other colours than those of today".into());
    }
    let (pixels, _) = picture.data.as_chunks();
    let pixels = pixels.iter();
    let pixels = pixels.flat_map(|&[blue, green, red, _]| [red, green, blue]);
    let picture = RgbImage::from_raw(width.into(), height.into(), pixels.collect());
    picture.ok_or_else(|| "the screen gave only a part of the picture".into())
}

/// Makes a file of a picture, or of a part of it, with one pixel for each of the window's. `None`
/// if there is nothing of that part.
#[cfg(any(unix, test))]
pub fn cut(picture: &RgbImage, part: Option<Bounds<Pixels>>, density: f32) -> Option<Vec<u8>> {
    let (width, height) = picture.dimensions();
    let (mut left, mut top, mut right, mut bottom) = (0, 0, width, height);
    if let Some(part) = part {
        let pixel = |at: Pixels, most: u32| ((f32::from(at) * density).round() as u32).min(most);
        (left, right) = (pixel(part.left(), width), pixel(part.right(), width));
        (top, bottom) = (pixel(part.top(), height), pixel(part.bottom(), height));
    }
    let (width, height) = (right - left, bottom - top);
    let scaled = |pixels: u32| (pixels as f32 / density).round() as u32;
    if scaled(width) == 0 || scaled(height) == 0 {
        return None;
    }
    let mut part = imageops::crop_imm(picture, left, top, width, height).to_image();
    if density != 1. {
        part = imageops::thumbnail(&part, scaled(width), scaled(height));
    }
    let mut png = Cursor::new(Vec::new());
    part.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px, size};
    use image::Rgb;

    use super::*;

    #[test]
    fn a_part_has_the_size_that_it_has_in_the_window() {
        // Two by two of the window's pixels on a screen with twice as many, one of them red.
        let red = |x, y| if x >= 2 && y < 2 { 255 } else { 0 };
        let picture = RgbImage::from_fn(4, 4, |x, y| Rgb([red(x, y), 0, 0]));
        let read = |png: Vec<u8>| image::load_from_memory(&png).unwrap().into_rgb8();

        let whole = read(cut(&picture, None, 2.).unwrap());
        assert_eq!(whole.dimensions(), (2, 2));
        let part = Bounds::new(point(px(1.), px(0.)), size(px(50.), px(1.)));
        let part = read(cut(&picture, Some(part), 2.).unwrap());
        assert_eq!(part.dimensions(), (1, 1));
        assert_eq!(part.get_pixel(0, 0), whole.get_pixel(1, 0));
        assert_eq!(part.get_pixel(0, 0), &Rgb([255, 0, 0]));

        let outside = Bounds::new(point(px(9.), px(9.)), size(px(5.), px(5.)));
        assert_eq!(cut(&picture, Some(outside), 2.), None);
    }
}
