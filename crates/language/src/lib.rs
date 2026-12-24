//! The languages mia speaks, and every text in them.
//!
//! The texts are in `catalogues`, with a folder for each language and in it a file for each part of
//! mia, written in [Fluent](https://projectfluent.org). To add one, write it into the same file of
//! every language, under a name that says in a few words what the text says:
//!
//! ```ftl
//! branch-merged = { $count ->
//!     [one] Merged { $branch } with one commit
//!    *[other] Merged { $branch } with { $count } commits
//! }
//! ```
//!
//! The build makes a method of [`Language`] from it, here `l.branch_merged("main", 3)`. The
//! variables come in alphabetical order. One is a number if its plural form matters, or if it is
//! written as `{ NUMBER($count) }`, and else a `&str`.
//!
//! - A text is a whole sentence. The code never puts one together from pieces, because their
//!   order is different in another language.
//! - Chinese texts are written without spaces around words of another script: `合并到{ $branch }`.
//!   mia sets them.
//! - A text that not every language has, a variable that English does not know, and a text that
//!   is never used do not get through the checks.

mod catalogue;
mod domain;
mod spacing;

pub use domain::joined;

use std::borrow::Borrow;

use jiff::SignedDuration;
use serde::{Deserialize, Serialize};
use unic_langid::LanguageIdentifier;

/// A language of the interface. Each text in it is a method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    English,
    Chinese,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Chinese];

    /// The language of the user's system, as far as mia speaks it.
    pub fn of_system() -> Self {
        Self::of_locales(sys_locale::get_locales())
    }

    /// The first of the user's languages that mia speaks, or else English.
    fn of_locales(locales: impl IntoIterator<Item = String>) -> Self {
        let mut spoken = locales.into_iter().filter_map(|locale| {
            let wanted = full(&locale)?;
            let full = |it: &Self| full(it.tag()).expect("the tag is valid");
            let is_same_language = |it: &Self| full(it).language == wanted.language;
            let same = || Self::ALL.into_iter().filter(is_same_language);
            let is_read_alike = |it: &Self| full(it).script == wanted.script;
            same().find(is_read_alike).or_else(|| same().next())
        });
        spoken.next().unwrap_or(Self::English)
    }

    fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Chinese => "zh-Hans",
        }
    }

    /// A text without parameters. Texts with parameters match on the language.
    pub fn pick(self, english: &'static str, chinese: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Chinese => chinese,
        }
    }

    /// Things in a row, without a sentence around them.
    pub fn row(self, things: &[impl Borrow<str>]) -> String {
        things.join(self.between_things())
    }

    /// How long ago something happened, or has been going on, in its largest unit.
    pub fn elapsed(self, time: SignedDuration) -> String {
        let (minutes, hours) = (time.as_mins(), time.as_hours());
        match () {
            _ if minutes < 1 => self.just_now().into(),
            _ if hours < 1 => self.minutes(minutes),
            _ if hours < 24 => self.hours(hours),
            _ => self.days(hours / 24),
        }
    }

    /// How long it takes until something happens. Never less than it really takes.
    pub fn left(self, time: SignedDuration) -> String {
        let minutes = (time.as_secs() + 59) / 60;
        match minutes {
            ..120 => self.minutes(minutes),
            _ => self.hours((minutes + 59) / 60),
        }
    }
}

/// With the script and the region that go without saying: `zh-HK` is written in traditional
/// characters, and `pt-PT` in the same letters as `pt`.
fn full(locale: &str) -> Option<LanguageIdentifier> {
    let mut locale: LanguageIdentifier = locale.parse().ok()?;
    locale.maximize();
    Some(locale)
}

/// A name in the middle of a Chinese sentence: spaces set it apart, unless it is Chinese itself.
pub fn amid(name: &str) -> String {
    let space = |edge: Option<char>| if edge.is_some_and(is_cjk) { "" } else { " " };
    let (before, after) = (name.chars().next(), name.chars().next_back());
    format!("{}{name}{}", space(before), space(after))
}

/// Whether it belongs to a script that does not put spaces between words.
pub fn is_cjk(character: char) -> bool {
    matches!(
        character,
        '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{20000}'..='\u{3FFFF}'
    )
}

#[cfg(test)]
mod tests {
    use Language::*;

    use super::*;

    #[test]
    fn the_heading_counts_what_needs_the_user() {
        assert_eq!(Chinese.needs_you(0), "没有等你处理的事");
        assert_eq!(Chinese.needs_you(1), "1 件事等你决定");
        assert_eq!(Chinese.needs_you(12), "12 件事等你决定");
        assert_eq!(English.needs_you(0), "Nothing needs you");
        assert_eq!(English.needs_you(1), "One thing needs you");
        assert_eq!(English.needs_you(2), "Two things need you");
        assert_eq!(English.needs_you(9), "Nine things need you");
        assert_eq!(English.needs_you(10), "10 things need you");
    }

    #[test]
    fn times_are_short_and_in_their_largest_unit() {
        for (seconds, english, chinese) in [
            (-30, "now", "刚刚"),
            (59, "now", "刚刚"),
            (60, "1 min", "1 分"),
            (6 * 60 + 59, "6 min", "6 分"),
            (3600, "1 h", "1 小时"),
            (24 * 3600 - 1, "23 h", "23 小时"),
            (24 * 3600, "1 d", "1 天"),
            (40 * 24 * 3600, "40 d", "40 天"),
        ] {
            let time = SignedDuration::from_secs(seconds);
            assert_eq!(English.elapsed(time), english);
            assert_eq!(Chinese.elapsed(time), chinese);
        }
    }

    #[test]
    fn nobody_comes_back_too_early() {
        for (seconds, english, chinese) in [
            (1, "1 min", "1 分"),
            (60, "1 min", "1 分"),
            (61, "2 min", "2 分"),
            (119 * 60, "119 min", "119 分"),
            (119 * 60 + 1, "2 h", "2 小时"),
            (120 * 60 + 1, "3 h", "3 小时"),
        ] {
            let time = SignedDuration::from_secs(seconds);
            assert_eq!(English.left(time), english);
            assert_eq!(Chinese.left(time), chinese);
        }
    }

    #[test]
    fn only_a_foreign_name_is_set_apart_in_a_chinese_sentence() {
        for (name, sentence) in [
            ("阿青", "让阿青继续"),
            ("Celia", "让 Celia 继续"),
            ("小 Q", "让小 Q 继续"),
        ] {
            assert_eq!(format!("让{}继续", amid(name)), sentence);
        }
    }

    #[test]
    fn mia_speaks_the_first_language_of_the_user_that_it_knows() {
        for (locales, language) in [
            (&["zh-CN"][..], Chinese),
            (&["zh"], Chinese),
            (&["en-GB"], English),
            (&["de-DE", "zh-Hans-SG", "en"], Chinese),
            (&["ja", "en-US", "zh-CN"], English),
            // Rather in other characters than in another language.
            (&["zh-HK", "en"], Chinese),
            (&["de-DE"], English),
            (&["C", ""], English),
            (&[], English),
        ] {
            let system = locales.iter().map(|locale| locale.to_string());
            assert_eq!(Language::of_locales(system), language, "{locales:?}");
        }
    }
}
