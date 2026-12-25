//! The language of the window.

use std::{ops::Deref, rc::Rc};

use gpui_kit::{
    App, Context, FontFallbacks, Global, Window,
    component::{self, menu::PopupMenu},
};
pub use mia_language::is_cjk;
use serde::{Deserialize, Serialize};

/// The language of the window, with every text of `mia_language`. The views add what they say
/// about things such as a state or an error, which have a text for each case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Language(mia_language::Language);

impl Language {
    pub const EN: Self = Self(mia_language::Language::EN);
    pub const JA: Self = Self(mia_language::Language::JA);
    pub const ZH_HANS: Self = Self(mia_language::Language::ZH_HANS);
    pub const ZH_HANT: Self = Self(mia_language::Language::ZH_HANT);

    pub fn all() -> impl Iterator<Item = Self> + Clone {
        mia_language::Language::all().map(Self)
    }

    /// Where the letters come from that a font lacks.
    pub(crate) fn fallbacks(self) -> FontFallbacks {
        let fonts = self.fonts().split(", ").map(str::to_owned);
        FontFallbacks::from_fonts(fonts.collect())
    }
}

impl From<mia_language::Language> for Language {
    fn from(language: mia_language::Language) -> Self {
        Self(language)
    }
}

impl Deref for Language {
    type Target = mia_language::Language;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Global for Language {}

/// Reads the language of the interface.
pub trait ActiveLanguage {
    fn language(&self) -> Language;
}

impl ActiveLanguage for App {
    fn language(&self) -> Language {
        *self.global::<Language>()
    }
}

/// Speaks the given language from now on, or the system's when it is `None`.
pub fn choose_language(language: Option<Language>, cx: &mut App) {
    let language = language.unwrap_or_else(|| Language(mia_language::Language::of_system()));
    cx.set_global(language);
    component::set_locale(language.locale_of_the_components());
    cx.refresh_windows();
}

/// Fills a [`PopupMenu`] and fills it anew whenever the language changes while it is open.
pub(crate) fn live_menu(
    fill: impl Fn(PopupMenu, Language, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    let fill = Rc::new(fill);
    move |menu, window, cx| {
        let again = fill.clone();
        cx.observe_global_in::<Language>(window, move |menu, window, cx| {
            let l = cx.language();
            let again = again.clone();
            menu.rebuild(window, cx, |menu, window, cx| again(menu, l, window, cx));
        })
        .detach();
        fill(menu, cx.language(), window, cx)
    }
}
