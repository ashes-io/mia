//! Makes the small picture that stands for somebody out of a file of the user.

use std::{
    fs::File,
    io::{self, Cursor, Read as _},
    path::Path,
};

use gpui_kit::{App, AppContext as _, Entity, PathPromptOptions, SharedString, Task};
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, imageops::FilterType};
use mia_domain::{Command, Picture, PictureId};
use uuid::Uuid;

use crate::{Language, window::desk::Desk};

/// No photograph is larger.
const MOST_BYTES: u64 = 64 * 1024 * 1024;

/// How many pixels wide and high the picture is at most.
const SIDE: u32 = 512;

/// Why a file cannot be made into a picture.
#[derive(Clone, Debug, PartialEq)]
pub enum NoPicture {
    Unreadable(String),
    /// It is of another kind, or damaged.
    NoImage,
}

/// Lets the user pick a file, and has mia keep the middle of the image in it. `None` if they have
/// picked nothing, or if mia cannot keep it, which the desk says by itself.
pub fn choose_picture(
    desk: &Entity<Desk>,
    cx: &mut App,
) -> Task<Option<Result<(PictureId, Picture), NoPicture>>> {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    let desk = desk.downgrade();
    cx.spawn(async move |cx| {
        let mut paths = chosen.await.ok()?.ok()??;
        let path = paths.pop()?;
        let picture = cx
            .background_spawn(async move { read_picture(&path) })
            .await;
        let picture = match picture {
            Ok(picture) => picture,
            Err(problem) => return Some(Err(problem)),
        };
        let id = Uuid::now_v7().into();
        let command = Command::KeepPicture {
            id,
            picture: picture.clone(),
        };
        let kept = desk.update(cx, |desk, cx| desk.order(command, cx)).ok()?;
        kept.await.then_some(Ok((id, picture)))
    })
}

/// The middle of the image in this file, upright and small. This takes a moment.
pub fn read_picture(path: &Path) -> Result<Picture, NoPicture> {
    let mut bytes = Vec::new();
    let file = File::open(path).and_then(|file| file.take(MOST_BYTES).read_to_end(&mut bytes));
    file.map_err(|error: io::Error| NoPicture::Unreadable(error.to_string()))?;
    small(&bytes).ok().flatten().ok_or(NoPicture::NoImage)
}

fn small(bytes: &[u8]) -> image::ImageResult<Option<Picture>> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let side = image.width().min(image.height()).min(SIDE);
    let image = image.resize_to_fill(side, side, FilterType::Lanczos3);
    let mut png = Vec::new();
    let image = DynamicImage::from(image.into_rgba8());
    image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok(Picture::new(png))
}

impl Language {
    pub fn no_picture(self, problem: &NoPicture) -> SharedString {
        match problem {
            NoPicture::Unreadable(reason) => self.picture_unreadable(reason).into(),
            NoPicture::NoImage => self.picture_unknown().into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use image::{Rgb, RgbImage};
    use tempfile::tempdir;

    use super::*;

    const RED: Rgb<u8> = Rgb([220, 30, 30]);
    const BLUE: Rgb<u8> = Rgb([30, 30, 220]);

    fn decoded(picture: &Picture) -> RgbImage {
        let image = image::load_from_memory(picture.content()).unwrap();
        image.into_rgb8()
    }

    #[test]
    fn the_middle_of_a_photograph_becomes_a_small_square() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("me.jpg");
        // Red to the left and right of a blue square.
        let photograph = RgbImage::from_fn(1600, 800, |x, _| match x {
            400..1200 => BLUE,
            _ => RED,
        });
        photograph.save(&path).unwrap();
        let picture = decoded(&read_picture(&path).unwrap());
        assert_eq!(picture.dimensions(), (512, 512));
        for (x, y) in [(8, 8), (256, 256), (503, 503)] {
            let Rgb([red, _, blue]) = *picture.get_pixel(x, y);
            assert!(blue > 180 && red < 80, "{x} {y}");
        }
    }

    #[test]
    fn a_tiny_image_is_not_blown_up() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("tiny.png");
        RgbImage::from_pixel(20, 30, RED).save(&path).unwrap();
        let picture = decoded(&read_picture(&path).unwrap());
        assert_eq!(picture.dimensions(), (20, 20));
    }

    #[test]
    fn what_is_no_image_is_refused() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("letter.png");
        fs::write(&path, "Dear Lin").unwrap();
        assert_eq!(read_picture(&path), Err(NoPicture::NoImage));
        let gone = read_picture(&folder.path().join("gone.png"));
        assert!(matches!(gone, Err(NoPicture::Unreadable(_))), "{gone:?}");
    }
}
