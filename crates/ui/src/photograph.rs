//! Makes pictures out of images that the user has: a small one that stands for somebody, or a whole
//! one for an agent.

use std::{
    fs::File,
    io::{self, BufReader, Cursor, Read as _},
    path::Path,
};

use gpui_kit::{App, AppContext as _, Entity, PathPromptOptions, SharedString, Task};
use image::{
    DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, ImageResult,
    codecs::jpeg::JpegEncoder, imageops::FilterType, metadata::Orientation,
};
use mia_domain::{Command, Picture, PictureId};
use uuid::Uuid;

use crate::{Language, window::desk::Desk};

/// No photograph is larger.
const MOST_BYTES: u64 = 64 * 1024 * 1024;

/// How many pixels wide and high the picture is at most.
const SIDE: u32 = 512;

/// How many pixels wide and high a whole picture is at most. Some providers take none that are
/// larger.
const WHOLE_SIDE: u32 = 2000;

/// Hardly anybody sees a difference to a better one, which would be far larger.
const QUALITY: u8 = 85;

/// Why a file cannot be made into a picture.
#[derive(Clone, Debug, PartialEq)]
pub enum NoPicture {
    Unreadable(String),
    /// It is of another kind, or damaged.
    NoImage,
    /// No agent would take it, not even smaller.
    TooLarge,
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
    small(&read(path)?).ok().flatten().ok_or(NoPicture::NoImage)
}

/// Whether a file begins like an image that can be read, whatever its name says.
pub fn is_image(path: &Path) -> bool {
    let reader = File::open(path).map(BufReader::new).map(ImageReader::new);
    let reader = reader.and_then(ImageReader::with_guessed_format);
    let format = reader.ok().and_then(|reader| reader.format());
    format.is_some_and(|format| format.reading_enabled())
}

/// All of the image in this file, for an agent. This takes a moment.
pub fn read_whole(path: &Path) -> Result<Picture, NoPicture> {
    whole(read(path)?)
}

/// All of an image, for an agent: untouched if that will do, and else upright and no larger than
/// it may be. This takes a moment.
pub fn whole(bytes: Vec<u8>) -> Result<Picture, NoPicture> {
    let (image, stands) = decode(&bytes).map_err(|_| NoPicture::NoImage)?;
    let fits = image.width().max(image.height()) <= WHOLE_SIDE;
    if fits
        && stands == Orientation::NoTransforms
        && let Some(picture) = Picture::new(bytes)
    {
        return Ok(picture);
    }
    let image = match fits {
        true => image,
        false => image.resize(WHOLE_SIDE, WHOLE_SIDE, FilterType::Lanczos3),
    };
    let sharp = png(&image).ok().and_then(Picture::new);
    let picture = sharp.or_else(|| jpeg(image).ok().and_then(Picture::new));
    picture.ok_or(NoPicture::TooLarge)
}

fn read(path: &Path) -> Result<Vec<u8>, NoPicture> {
    let mut bytes = Vec::new();
    let file = File::open(path).and_then(|file| file.take(MOST_BYTES).read_to_end(&mut bytes));
    file.map_err(|error: io::Error| NoPicture::Unreadable(error.to_string()))?;
    Ok(bytes)
}

/// The image, upright, and how it lay in the file.
fn decode(bytes: &[u8]) -> ImageResult<(DynamicImage, Orientation)> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok((image, orientation))
}

fn png(image: &DynamicImage) -> ImageResult<Vec<u8>> {
    let mut png = Vec::new();
    image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok(png)
}

fn jpeg(image: DynamicImage) -> ImageResult<Vec<u8>> {
    let mut jpeg = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut jpeg, QUALITY);
    image.into_rgb8().write_with_encoder(encoder)?;
    Ok(jpeg)
}

fn small(bytes: &[u8]) -> ImageResult<Option<Picture>> {
    let (image, _) = decode(bytes)?;
    let side = image.width().min(image.height()).min(SIDE);
    let image = image.resize_to_fill(side, side, FilterType::Lanczos3);
    Ok(Picture::new(png(&image.into_rgba8().into())?))
}

impl Language {
    pub fn no_picture(self, problem: &NoPicture) -> SharedString {
        match problem {
            NoPicture::Unreadable(reason) => self.picture_unreadable(reason).into(),
            NoPicture::NoImage => self.picture_unknown().into(),
            NoPicture::TooLarge => self.picture_too_large().into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use image::{ImageEncoder as _, Rgb, RgbImage};
    use mia_domain::PictureKind;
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

    /// So noisy that no compression makes it small.
    fn noise(width: u32, height: u32) -> RgbImage {
        let mut random = 1_u32;
        RgbImage::from_fn(width, height, |_, _| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [red, green, blue, _] = random.to_be_bytes();
            Rgb([red, green, blue])
        })
    }

    #[test]
    fn a_whole_picture_stays_as_it_is_if_an_agent_can_take_it() {
        let sizes = [(1920, 1080), (4000, 1000), (1000, 4000)];
        let taken = sizes.map(|(width, height)| {
            let image = RgbImage::from_pixel(width, height, RED);
            let file = png(&image.into()).unwrap();
            let picture = whole(file.clone()).unwrap();
            (decoded(&picture).dimensions(), picture.content() == file)
        });
        let expected = [
            ((1920, 1080), true),
            ((2000, 500), false),
            ((500, 2000), false),
        ];
        assert_eq!(taken, expected);
    }

    #[test]
    fn a_whole_picture_that_is_too_heavy_becomes_a_jpeg() {
        let file = png(&noise(1200, 1120).into()).unwrap();
        assert!(file.len() > Picture::MOST_BYTES);
        let picture = whole(file).unwrap();
        assert_eq!(picture.kind(), PictureKind::Jpeg);
        assert_eq!(decoded(&picture).dimensions(), (1200, 1120));
    }

    #[test]
    fn a_photograph_for_an_agent_is_turned_upright() {
        let mut photograph = Vec::new();
        let mut encoder = JpegEncoder::new(&mut photograph);
        // What a camera writes that was held on its side: a quarter turn to the right.
        let turned = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        encoder.set_exif_metadata(turned.to_vec()).unwrap();
        let red_above_blue = RgbImage::from_fn(60, 40, |_, y| if y < 20 { RED } else { BLUE });
        red_above_blue.write_with_encoder(encoder).unwrap();
        let picture = decoded(&whole(photograph).unwrap());
        assert_eq!(picture.dimensions(), (40, 60));
        let Rgb([_, _, left]) = *picture.get_pixel(5, 30);
        let Rgb([right, _, _]) = *picture.get_pixel(35, 30);
        assert!(left > 180 && right > 180, "{left} {right}");
    }

    #[test]
    fn what_is_no_image_is_refused() {
        let folder = tempdir().unwrap();
        let path = folder.path().join("letter.png");
        fs::write(&path, "Dear Lin").unwrap();
        assert_eq!(read_picture(&path), Err(NoPicture::NoImage));
        assert_eq!(read_whole(&path), Err(NoPicture::NoImage));
        assert!(!is_image(&path));
        let gone = read_picture(&folder.path().join("gone.png"));
        assert!(matches!(gone, Err(NoPicture::Unreadable(_))), "{gone:?}");
    }
}
