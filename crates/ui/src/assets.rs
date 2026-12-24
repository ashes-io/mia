//! What mia brings along: its fonts, its icons, the faces of bots and the signs of states.

use std::borrow::Cow;

use gpui_kit::{assets::Assets as LibraryAssets, *};

use crate::icon;

/// The font of the interface.
pub const SANS: &str = "Figtree";
/// The font of code and terminals.
pub const MONO: &str = "JetBrains Mono";

/// Where faces and icons come from. Give it to `Application::with_assets`.
pub struct Assets;

macro_rules! drawings {
    ($folder:literal: $($name:literal),* $(,)?) => {
        [$((
            concat!($folder, "/", $name, ".svg"),
            include_bytes!(concat!("../assets/", $folder, "/", $name, ".svg")).as_slice(),
        )),*]
    };
}

const FACES: [(&str, &[u8]); 5] = drawings![
    "faces": "pointed", "round", "tall", "folded", "eyes",
];

const SIGNS: [(&str, &[u8]); 8] = drawings![
    "signs": "at-work", "needs-you", "waiting", "planned", "done", "failed", "stopped", "unknown",
];

const MARK: [(&str, &[u8]); 1] = [("mark.svg", include_bytes!("../assets/mark.svg"))];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let own = FACES
            .iter()
            .chain(&SIGNS)
            .chain(&MARK)
            .find(|(name, _)| *name == path);
        match own.map(|(_, svg)| *svg).or_else(|| icon::load(path)) {
            Some(svg) => Ok(Some(Cow::Borrowed(svg))),
            // What the component library draws itself and mia has nothing for.
            None => LibraryAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        LibraryAssets.list(path)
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
            "Figtree",
            "JetBrainsMono-Regular",
            "JetBrainsMono-Bold",
        ])
        .expect("the bundled fonts are valid");
}
