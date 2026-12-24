use std::{fmt, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::PictureId;

/// How the user appears in mia.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    /// `None` until they have said it.
    pub name: Option<String>,
    pub picture: Option<PictureId>,
}

impl UserSettings {
    /// The part of the settings that holds this.
    pub const NAME: &str = "user";
}

/// A small square picture of the user's own, as a PNG. Copies of it share its bytes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<u8>", into = "Vec<u8>")]
pub struct Picture(Arc<[u8]>);

impl Picture {
    /// How many pixels wide and high it is at most.
    pub const SIDE: u32 = 512;

    /// More than a PNG of that size needs.
    const MOST_BYTES: usize = 2 * 1024 * 1024;

    /// `None` if this is no PNG, or far too large for one of this size.
    pub fn new(png: Vec<u8>) -> Option<Self> {
        let fits = png.starts_with(b"\x89PNG\r\n\x1a\n") && png.len() <= Self::MOST_BYTES;
        fits.then(|| Self(png.into()))
    }

    /// The PNG.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl TryFrom<Vec<u8>> for Picture {
    type Error = &'static str;

    fn try_from(png: Vec<u8>) -> Result<Self, Self::Error> {
        Self::new(png).ok_or("this is no small PNG")
    }
}

impl From<Picture> for Vec<u8> {
    fn from(picture: Picture) -> Self {
        picture.0.to_vec()
    }
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Picture({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_png_of_modest_size() {
        let png = b"\x89PNG\r\n\x1a\n and so on".to_vec();
        assert_eq!(Picture::new(png.clone()).unwrap().bytes(), png);
        assert_eq!(Picture::new(b"GIF89a".to_vec()), None);
        let picture = Picture::new(png.clone()).unwrap();
        let kept = serde_json::to_string(&picture).unwrap();
        assert_eq!(serde_json::from_str::<Picture>(&kept).unwrap(), picture);
        assert!(serde_json::from_str::<Picture>("[71, 73, 70]").is_err());
        assert_eq!(Picture::new([png, vec![0; 2 * 1024 * 1024]].concat()), None);
    }
}
