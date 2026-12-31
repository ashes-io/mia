//! What mia brings along: its fonts, its icons, the signs of states, the drawings of formations and the dots of banners.

use std::borrow::Cow;

use gpui_kit::{
    assets::Assets as LibraryAssets,
    base::{Root, RootPlugin},
    *,
};

use crate::{ActiveLanguage as _, icon, portrait};

/// The font of the interface.
pub const SANS: &str = "Figtree";
/// The font of code and terminals.
pub const MONO: &str = "JetBrains Mono";

/// Where icons and signs come from. Give it to `Application::with_assets`.
pub struct Assets;

macro_rules! drawings {
    ($folder:literal: $($name:literal),* $(,)?) => {
        [$((
            concat!($folder, "/", $name, ".svg"),
            include_bytes!(concat!("../assets/", $folder, "/", $name, ".svg")).as_slice(),
        )),*]
    };
}

const SIGNS: [(&str, &[u8]); 10] = drawings![
    "signs": "at-work", "needs-you", "waiting", "planned", "done", "failed", "stopped", "unknown",
    "news", "ring",
];

const FORMATIONS: [(&str, &[u8]); 4] =
    drawings!["formations": "orchestrator", "swarm", "teamwork", "workflow"];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let mut own = SIGNS.iter().chain(&FORMATIONS);
        let own = own.find(|(name, _)| *name == path);
        if let Some(dots) = portrait::dots(path) {
            return Ok(Some(Cow::Owned(dots.into_bytes())));
        }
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
    Root::register_plugin(cx, |_, _| FontsOfTheLanguage);
}

/// Gives every window the fonts of the language it speaks. By itself the system would choose them,
/// and it may speak another one.
struct FontsOfTheLanguage;

impl RootPlugin for FontsOfTheLanguage {
    fn style(&self, surface: &mut Stateful<Div>, _: &mut Window, cx: &mut App) {
        surface.text_style().font_fallbacks = Some(cx.language().fallbacks());
    }

    fn has_open_layers(&self, _: &App) -> bool {
        false
    }
}

impl Render for FontsOfTheLanguage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
