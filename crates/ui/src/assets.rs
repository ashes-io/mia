//! What mia brings along: its fonts, the faces of bots, and icons.

use std::borrow::Cow;

use gpui_kit::{assets::AllAssets, *};

/// The font of the interface.
pub const SANS: &str = "Instrument Sans";
/// The font of code and terminals.
pub const MONO: &str = "JetBrains Mono";

/// Where faces and icons come from. Give it to `Application::with_assets`.
pub struct Assets;

macro_rules! faces {
    ($($name:literal),* $(,)?) => {
        [$((
            concat!("faces/", $name, ".svg"),
            include_bytes!(concat!("../assets/faces/", $name, ".svg")).as_slice(),
        )),*]
    };
}

const FACES: [(&str, &[u8]); 10] = faces![
    "pointed",
    "round",
    "tall",
    "folded",
    "eyes-working",
    "eyes-idle",
    "eyes-needs-you",
    "eyes-failed",
    "eyes-paused",
    "eyes-unknown",
];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match FACES.iter().find(|(name, _)| *name == path) {
            Some((_, svg)) => Ok(Some(Cow::Borrowed(svg))),
            None => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let faces = FACES.iter().map(|(name, _)| *name);
        let mut found = AllAssets.list(path)?;
        found.extend(faces.filter(|name| name.starts_with(path)).map(Into::into));
        Ok(found)
    }
}

macro_rules! fonts {
    ($($file:literal),* $(,)?) => {
        vec![$(Cow::Borrowed(
            include_bytes!(concat!("../assets/fonts/", $file, ".ttf")).as_slice(),
        )),*]
    };
}

pub(crate) fn init(cx: &mut App) {
    cx.text_system()
        .add_fonts(fonts![
            "InstrumentSans-Regular",
            "InstrumentSans-Medium",
            "InstrumentSans-SemiBold",
            "JetBrainsMono-Regular",
            "JetBrainsMono-Bold",
        ])
        .expect("the bundled fonts are valid");
}
