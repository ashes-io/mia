//! Writes the names of files so that all of them come back the same. Linux lets a name be any
//! bytes, Windows lets it hold unpaired UTF-16 surrogates, and an agent may make such a file.

#[cfg(unix)]
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
#[cfg(windows)]
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Text wherever it can be.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written<'a> {
    Text(std::borrow::Cow<'a, str>),
    Bytes(Vec<u8>),
}

impl<'a> From<&'a Path> for Written<'a> {
    fn from(path: &'a Path) -> Self {
        match path.to_str() {
            Some(text) => Self::Text(text.into()),
            #[cfg(unix)]
            None => Self::Bytes(path.as_os_str().as_bytes().to_owned()),
            #[cfg(windows)]
            None => Self::Bytes(wide_to_le_bytes(path.as_os_str().encode_wide())),
        }
    }
}

impl From<Written<'_>> for PathBuf {
    fn from(written: Written) -> Self {
        match written {
            Written::Text(text) => text.into_owned().into(),
            #[cfg(unix)]
            Written::Bytes(bytes) => OsString::from_vec(bytes).into(),
            #[cfg(windows)]
            Written::Bytes(bytes) => OsString::from_wide(&wide_from_le_bytes(&bytes)).into(),
        }
    }
}

#[cfg(any(windows, test))]
fn wide_to_le_bytes(units: impl IntoIterator<Item = u16>) -> Vec<u8> {
    units.into_iter().flat_map(u16::to_le_bytes).collect()
}

#[cfg(any(windows, test))]
fn wide_from_le_bytes(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect()
}

pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    Written::from(path).serialize(serializer)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
    Written::deserialize(deserializer).map(Into::into)
}

/// The same for a list of them.
pub mod list {
    use super::*;

    pub fn serialize<S: Serializer>(paths: &[PathBuf], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(paths.iter().map(|path| Written::from(&**path)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<PathBuf>, D::Error> {
        let paths = Vec::<Written>::deserialize(deserializer)?;
        Ok(paths.into_iter().map(Into::into).collect())
    }
}

/// The same when there may be none.
pub mod option {
    use super::*;

    pub fn serialize<S: Serializer>(
        path: &Option<PathBuf>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        path.as_deref().map(Written::from).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<PathBuf>, D::Error> {
        let path = Option::<Written>::deserialize(deserializer)?;
        Ok(path.map(Into::into))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct Holder {
        #[serde(with = "super")]
        one: PathBuf,
        #[serde(with = "super::list")]
        many: Vec<PathBuf>,
        #[serde(with = "super::option")]
        some: Option<PathBuf>,
        #[serde(with = "super::option")]
        none: Option<PathBuf>,
    }

    #[test]
    fn text_and_non_utf8_paths_round_trip_without_loss() {
        assert_eq!(
            wide_to_le_bytes([0x0061, 0xd800, 0x0062]),
            vec![0x61, 0x00, 0x00, 0xd8, 0x62, 0x00]
        );
        assert_eq!(
            wide_from_le_bytes(&[0x61, 0x00, 0x00, 0xd8, 0x62, 0x00]),
            vec![0x0061, 0xd800, 0x0062]
        );

        #[cfg(unix)]
        let (odd, odd_json) = (
            PathBuf::from(OsString::from_vec(vec![b'a', 0xff, b'b'])),
            "[97,255,98]",
        );
        #[cfg(windows)]
        let (odd, odd_json) = (
            PathBuf::from(OsString::from_wide(&[0x0061, 0xd800, 0x0062])),
            "[97,0,0,216,98,0]",
        );

        let text = PathBuf::from("src/解码.rs");
        let holder = Holder {
            one: odd.clone(),
            many: vec![text.clone(), odd],
            some: Some(text),
            none: None,
        };
        let written = serde_json::to_string(&holder).unwrap();
        assert_eq!(
            written,
            format!(
                r#"{{"one":{odd_json},"many":["src/解码.rs",{odd_json}],"some":"src/解码.rs","none":null}}"#
            )
        );
        let read: Holder = serde_json::from_str(&written).unwrap();
        assert_eq!(read, holder);
    }
}
