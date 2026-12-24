//! The language of the window.

use std::ops::Deref;

use gpui_kit::{App, Global, component};
pub use mia_language::{amid, is_cjk};
use serde::{Deserialize, Serialize};

/// The language of the window, with every text of `mia_language`. The views add what they say
/// about things such as a state or an error, which have a text for each case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Language(mia_language::Language);

#[allow(
    non_upper_case_globals,
    reason = "they still stand for the two variants"
)]
impl Language {
    pub const English: Self = Self(mia_language::Language::English);
    pub const Chinese: Self = Self(mia_language::Language::Chinese);
    pub const ALL: [Self; 2] = [Self::English, Self::Chinese];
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
    component::set_locale(language.pick("en", "zh-CN"));
    cx.refresh_windows();
}
