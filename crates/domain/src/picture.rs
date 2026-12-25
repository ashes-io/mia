use std::{fmt, sync::Arc};

use base64::prelude::{BASE64_STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

/// A picture as the content of a file, small enough for every agent. Copies of it share its bytes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Picture {
    content: Arc<[u8]>,
    kind: PictureKind,
}

/// The kinds that every agent takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureKind {
    Png,
    Jpeg,
}

/// Why a file cannot be made into a picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum NoPicture {
    #[error("the file cannot be read: {0}")]
    Unreadable(String),
    /// It is of another kind, or damaged.
    #[error("this is no image that mia knows")]
    NoImage,
    /// No agent would take it, not even smaller.
    #[error("this image is too large")]
    TooLarge,
}

impl Picture {
    /// How many bytes it has at most. The strictest provider takes 5 MiB of base64.
    pub const MOST_BYTES: usize = 5 * 1024 * 1024 / 4 * 3;

    /// `None` if this is neither PNG nor JPEG, or too large.
    pub fn new(content: Vec<u8>) -> Option<Self> {
        let kind = PictureKind::of(&content)?;
        (content.len() <= Self::MOST_BYTES).then(|| Self {
            content: content.into(),
            kind,
        })
    }

    pub fn content(&self) -> &[u8] {
        &self.content
    }

    pub fn kind(&self) -> PictureKind {
        self.kind
    }

    pub fn to_base64(&self) -> String {
        BASE64_STANDARD.encode(&self.content)
    }
}

impl PictureKind {
    pub const ALL: [Self; 2] = [Self::Png, Self::Jpeg];

    fn of(content: &[u8]) -> Option<Self> {
        let begins = |kind: &Self| {
            content.starts_with(match kind {
                Self::Png => b"\x89PNG\r\n\x1a\n",
                Self::Jpeg => b"\xff\xd8\xff",
            })
        };
        Self::ALL.into_iter().find(begins)
    }

    pub fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }

    /// How the names of its files end.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }
}

impl TryFrom<String> for Picture {
    type Error = &'static str;

    fn try_from(base64: String) -> Result<Self, Self::Error> {
        let content = BASE64_STANDARD.decode(base64).ok();
        content.and_then(Self::new).ok_or("this is no picture")
    }
}

impl From<Picture> for String {
    fn from(picture: Picture) -> Self {
        picture.to_base64()
    }
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Picture({:?}, {} bytes)", self.kind, self.content.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n and so on";

    #[test]
    fn a_picture_is_a_png_or_a_jpeg_that_is_not_too_large() {
        let png = Picture::new(PNG.into()).unwrap();
        assert_eq!((png.content(), png.kind()), (PNG, PictureKind::Png));
        let jpeg = Picture::new(b"\xff\xd8\xff\xe0 and so on".into()).unwrap();
        assert_eq!(jpeg.kind(), PictureKind::Jpeg);
        assert_eq!(Picture::new(b"GIF89a".into()), None);
        assert_eq!(Picture::new(Vec::new()), None);

        let padded = |length| [PNG, &vec![0; length - PNG.len()]].concat();
        assert!(Picture::new(padded(3_932_160)).is_some());
        assert_eq!(Picture::new(padded(3_932_161)), None);
    }

    #[test]
    fn a_picture_is_passed_on_as_text_and_is_checked_again() {
        let picture = Picture::new(PNG.into()).unwrap();
        let text = serde_json::to_string(&picture).unwrap();
        assert_eq!(text, r#""iVBORw0KGgogYW5kIHNvIG9u""#);
        assert_eq!(serde_json::from_str::<Picture>(&text).unwrap(), picture);
        assert!(serde_json::from_str::<Picture>(r#""R0lGODlh""#).is_err());
    }
}
