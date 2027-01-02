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
//!
//! A further language is a further folder, named after its tag. The code does not know of it: what
//! mia needs besides, such as the fonts to look in, is in `common.ftl`.

pub mod acts;
mod asks;
mod called;
mod catalogue;
pub mod completion;
mod domain;
pub mod mentions;
mod mission;
#[cfg(feature = "pseudo")]
mod pseudo;
mod region;
pub mod review;
mod said;
mod spacing;
mod standing;
pub mod work;

pub use asks::{Also, Answers, Asker, Asks, Does, Look, Way};
pub use called::Called;
pub use domain::joined;
pub use mission::MissionStands;
pub use region::Day;
pub use standing::Standing;

use std::borrow::Borrow;

use jiff::SignedDuration;
use mia_domain::Workbench;
use serde::{Deserialize, Serialize};
use unic_langid::LanguageIdentifier;

use catalogue::CATALOGUES;

/// A language of the interface: any that has a folder among the catalogues, by its place there.
/// Each has a constant, such as `Language::ZH_HANS`, and each text is a method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Language(usize);

impl Language {
    /// Only for tests: English in other letters, and half as long again.
    #[cfg(feature = "pseudo")]
    pub const PSEUDO: Self = Self(usize::MAX);

    pub fn all() -> impl Iterator<Item = Self> + Clone {
        (0..CATALOGUES.len()).map(Self)
    }

    /// Such as `zh-Hans`.
    pub fn tag(self) -> &'static str {
        self.entry().0
    }

    /// What the user has chosen in the window, which keeps it among the settings, or else the
    /// language of their system.
    pub fn of_user(workbench: &Workbench) -> Self {
        let memory = workbench.settings.get("window");
        let chosen = memory.and_then(|memory| Self::deserialize(memory.get("language")?).ok());
        chosen.unwrap_or_else(Self::of_system)
    }

    /// The language of the user's system, as far as mia speaks it.
    pub fn of_system() -> Self {
        Self::of_locales(sys_locale::get_locales())
    }

    /// Resolves a stored or BCP-47 language tag (such as `"en"`, `"ja"`, `"zh-Hans"`, `"zh-TW"`),
    /// falling back to [`Self::EN`] when unknown.
    pub fn of_tag(tag: &str) -> Self {
        let tag = tag.trim();
        #[cfg(feature = "pseudo")]
        if tag == Self::PSEUDO.tag() {
            return Self::PSEUDO;
        }
        let normalized = match tag {
            "English" => "en",
            "Chinese" => "zh-Hans",
            other => other,
        };
        if let Some(exact) = Self::all().find(|it| it.tag().eq_ignore_ascii_case(normalized)) {
            return exact;
        }
        Self::of_locales([normalized.to_owned()])
    }

    /// The first of the user's languages that mia speaks, or else English.
    fn of_locales(locales: impl IntoIterator<Item = String>) -> Self {
        let mut spoken = locales.into_iter().filter_map(|locale| {
            let wanted = full(&locale)?;
            let full = |it: &Self| full(it.tag()).expect("the tag is valid");
            let is_same_language = |it: &Self| full(it).language == wanted.language;
            let same = || Self::all().filter(is_same_language);
            let is_read_alike = |it: &Self| full(it).script == wanted.script;
            same().find(is_read_alike).or_else(|| same().next())
        });
        spoken.next().unwrap_or(Self::EN)
    }

    /// Things in a row, without a sentence around them.
    pub fn row(self, things: &[impl Borrow<str>]) -> String {
        things.join(self.between_things())
    }

    /// Whole sentences, one after the other.
    pub fn sentences(self, sentences: &[impl Borrow<str>]) -> String {
        sentences.join(self.between_sentences())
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
        let minutes = ((time.as_secs() + 59) / 60).max(1);
        match minutes {
            ..120 => self.minutes(minutes),
            _ => self.hours((minutes + 59) / 60),
        }
    }

    /// How long something took, to the second as long as that says something. A moment is not
    /// worth a word.
    pub fn lasted(self, time: SignedDuration) -> Option<String> {
        let seconds = time.as_secs().max(0);
        Some(match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
            (0, 0, 0) => return None,
            (0, 0, _) => self.seconds(seconds),
            (0, minutes, 0) => self.minutes(minutes),
            (0, minutes, seconds) => {
                self.larger_and_smaller(&self.minutes(minutes), &self.seconds(seconds))
            }
            (hours, minutes, _) => {
                self.larger_and_smaller(&self.hours(hours), &self.minutes(minutes))
            }
        })
    }

    /// So many tokens, as exactly as it matters.
    pub fn tokens(self, count: u64) -> String {
        self.count_of_tokens(&rounded(count))
    }
}

/// A count as exactly as it matters.
pub fn rounded(count: u64) -> String {
    let (unit, sign) = match count {
        ..1_000 => return count.to_string(),
        1_000..1_000_000 => (1_000, "k"),
        _ => (1_000_000, "M"),
    };
    if count >= 10 * unit {
        return format!("{}{sign}", count / unit);
    }
    let few = format!("{:.1}", count as f64 / unit as f64);
    format!("{}{sign}", few.trim_end_matches(".0"))
}

/// It is stored by its tag.
impl From<Language> for String {
    fn from(language: Language) -> Self {
        language.tag().into()
    }
}

/// What this version of mia does not speak, but another one has stored, is the system's again.
impl From<String> for Language {
    fn from(stored: String) -> Self {
        #[cfg(feature = "pseudo")]
        if stored == Self::PSEUDO.tag() {
            return Self::PSEUDO;
        }
        let tag = match &*stored {
            // From when there were two languages, each with a name in the code.
            "English" => "en",
            "Chinese" => "zh-Hans",
            tag => tag,
        };
        let known = Self::all().find(|it| it.tag() == tag);
        known.unwrap_or_else(Self::of_system)
    }
}

/// With the script and the region that go without saying: `zh-HK` is written in traditional
/// characters, and `pt-PT` in the same letters as `pt`.
fn full(locale: &str) -> Option<LanguageIdentifier> {
    let mut locale: LanguageIdentifier = locale.parse().ok()?;
    locale.maximize();
    Some(locale)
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
    use super::*;

    const EN: Language = Language::EN;
    const ZH_HANS: Language = Language::ZH_HANS;

    #[test]
    fn the_heading_counts_what_needs_the_user() {
        assert_eq!(ZH_HANS.needs_you(0), "没有等你处理的事");
        assert_eq!(ZH_HANS.needs_you(1), "1 件事等你决定");
        assert_eq!(ZH_HANS.needs_you(12), "12 件事等你决定");
        assert_eq!(EN.needs_you(0), "Nothing needs you");
        assert_eq!(EN.needs_you(1), "One thing needs you");
        assert_eq!(EN.needs_you(2), "Two things need you");
        assert_eq!(EN.needs_you(9), "Nine things need you");
        assert_eq!(EN.needs_you(10), "10 things need you");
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
            assert_eq!(EN.elapsed(time), english);
            assert_eq!(ZH_HANS.elapsed(time), chinese);
        }
    }

    #[test]
    fn nobody_comes_back_too_early() {
        for (seconds, english, chinese) in [
            (0, "1 min", "1 分"),
            (1, "1 min", "1 分"),
            (60, "1 min", "1 分"),
            (61, "2 min", "2 分"),
            (119 * 60, "119 min", "119 分"),
            (119 * 60 + 1, "2 h", "2 小时"),
            (120 * 60 + 1, "3 h", "3 小时"),
        ] {
            let time = SignedDuration::from_secs(seconds);
            assert_eq!(EN.left(time), english);
            assert_eq!(ZH_HANS.left(time), chinese);
        }
    }

    #[test]
    fn a_time_is_told_as_exactly_as_it_matters() {
        for (seconds, english, chinese) in [
            (1, "1 s", "1 秒"),
            (59, "59 s", "59 秒"),
            (192, "3 min 12 s", "3 分 12 秒"),
            (300, "5 min", "5 分"),
            (3600 + 5 * 60 + 9, "1 h 5 min", "1 小时 5 分"),
        ] {
            let time = SignedDuration::from_secs(seconds);
            assert_eq!(EN.lasted(time).unwrap(), english);
            assert_eq!(ZH_HANS.lasted(time).unwrap(), chinese);
        }
        assert_eq!(EN.lasted(SignedDuration::from_millis(999)), None);
    }

    #[test]
    fn tokens_are_rounded() {
        for (count, expected) in [
            (0, "0 tokens"),
            (999, "999 tokens"),
            (1_000, "1k tokens"),
            (1_240, "1.2k tokens"),
            (48_900, "48k tokens"),
            (1_260_000, "1.3M tokens"),
            (2_000_000, "2M tokens"),
            (100_000_000, "100M tokens"),
        ] {
            assert_eq!(EN.tokens(count), expected);
        }
    }

    #[test]
    fn mia_speaks_the_first_language_of_the_user_that_it_knows() {
        for (locales, language) in [
            (&["zh-CN"][..], ZH_HANS),
            (&["zh"], ZH_HANS),
            (&["en-GB"], EN),
            (&["de-DE", "zh-Hans-SG", "en"], ZH_HANS),
            (&["fr", "en-US", "zh-CN"], EN),
            (&["ja-JP", "en"], Language::JA),
            (&["zh-TW"], Language::ZH_HANT),
            (&["zh-HK", "en"], Language::ZH_HANT),
            // Rather in other characters than in another language.
            (&["zh-Latn", "en"], ZH_HANS),
            (&["de-DE"], EN),
            (&["C", ""], EN),
            (&[], EN),
        ] {
            let system = locales.iter().map(|locale| locale.to_string());
            assert_eq!(Language::of_locales(system), language, "{locales:?}");
        }
    }

    #[test]
    fn a_language_is_stored_by_its_tag() {
        for language in Language::all() {
            let stored = serde_json::to_value(language).unwrap();
            assert_eq!(stored, language.tag());
            assert_eq!(
                serde_json::from_value::<Language>(stored).unwrap(),
                language
            );
        }
        for (before, now) in [("English", EN), ("Chinese", ZH_HANS)] {
            let read: Language = before.to_owned().into();
            assert_eq!(read, now);
        }
    }

    #[test]
    fn built_in_given_names_are_abundant_distinct_and_bounded() {
        use mia_domain::Gender;
        use std::collections::HashSet;

        for language in [Language::EN, Language::ZH_HANS, Language::ZH_HANT] {
            let males: Vec<_> = language.given_names(Gender::Male).collect();
            let females: Vec<_> = language.given_names(Gender::Female).collect();
            assert!(
                males.len() >= 120,
                "{}: only {} male names",
                language.tag(),
                males.len()
            );
            assert!(
                females.len() >= 120,
                "{}: only {} female names",
                language.tag(),
                females.len()
            );
            let male_set: HashSet<_> = males.iter().copied().collect();
            let female_set: HashSet<_> = females.iter().copied().collect();
            assert_eq!(
                male_set.len(),
                males.len(),
                "{}: duplicate male names",
                language.tag()
            );
            assert_eq!(
                female_set.len(),
                females.len(),
                "{}: duplicate female names",
                language.tag()
            );
            assert!(
                male_set.is_disjoint(&female_set),
                "{}: male and female pools overlap",
                language.tag()
            );

            for name in males.into_iter().chain(females) {
                let len = name.chars().count();
                if language == Language::EN {
                    assert!(
                        (3..=8).contains(&len) && name.chars().all(|ch| ch.is_ascii_alphabetic()),
                        "en name out of bounds: {name}"
                    );
                    assert_ne!(
                        name.to_ascii_lowercase(),
                        "mia",
                        "product name in pool: {name}"
                    );
                } else {
                    assert!(
                        (2..=3).contains(&len) && name.chars().all(is_cjk),
                        "{} name out of bounds: {name}",
                        language.tag()
                    );
                }
            }
        }

        #[cfg(feature = "pseudo")]
        for gender in Gender::ALL {
            let pseudo: HashSet<_> = Language::PSEUDO.given_names(gender).collect();
            assert!(pseudo.len() >= 120);
        }
    }
}
