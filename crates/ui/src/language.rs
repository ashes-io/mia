//! The two languages mia speaks.

use gpui_kit::{App, Global, component};
use jiff::SignedDuration;
use serde::{Deserialize, Serialize};

/// The language of the interface, and every text in it.
///
/// Each text is a method that states both languages side by side, so none can be missing in
/// one of them. Screens add their own texts in an `impl Language` next to their code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    English,
    Chinese,
}

impl Global for Language {}

impl Language {
    /// The language of the user's system.
    pub fn of_system() -> Self {
        Self::of_locale(&sys_locale::get_locale().unwrap_or_default())
    }

    fn of_locale(locale: &str) -> Self {
        if locale.starts_with("zh") {
            Self::Chinese
        } else {
            Self::English
        }
    }

    /// A text without parameters. Texts with parameters match on the language.
    pub fn pick(self, english: &'static str, chinese: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Chinese => chinese,
        }
    }

    /// The heading over everything that waits for the user.
    pub fn needs_you(self, count: usize) -> String {
        const WORDS: [&str; 9] = [
            "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine",
        ];
        match (self, count) {
            (Self::Chinese, 0) => "没有等你处理的事".into(),
            (Self::Chinese, _) => format!("{count} 件事等你决定"),
            (Self::English, 0) => "Nothing needs you".into(),
            (Self::English, 1) => "One thing needs you".into(),
            (Self::English, _) => match WORDS.get(count - 1) {
                Some(word) => format!("{word} things need you"),
                None => format!("{count} things need you"),
            },
        }
    }

    /// How long ago something happened, or has been going on, in its largest unit.
    pub fn elapsed(self, time: SignedDuration) -> String {
        let (minutes, hours) = (time.as_mins(), time.as_hours());
        let (count, unit) = match () {
            _ if minutes < 1 => return self.pick("now", "刚刚").into(),
            _ if hours < 1 => (minutes, self.pick("min", "分")),
            _ if hours < 24 => (hours, self.pick("h", "小时")),
            _ => (hours / 24, self.pick("d", "天")),
        };
        format!("{count} {unit}")
    }

    /// How long it takes until something happens. Never less than it really takes.
    pub fn left(self, time: SignedDuration) -> String {
        let minutes = (time.as_secs() + 59) / 60;
        match minutes {
            ..120 => format!("{minutes} {}", self.pick("min", "分")),
            _ => format!("{} {}", (minutes + 59) / 60, self.pick("h", "小时")),
        }
    }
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
    let language = language.unwrap_or_else(Language::of_system);
    cx.set_global(language);
    component::set_locale(language.pick("en", "zh-CN"));
    cx.refresh_windows();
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
    fn a_chinese_system_gets_chinese_and_any_other_english() {
        for (locale, language) in [
            ("zh-CN", Chinese),
            ("zh", Chinese),
            ("zh-Hant-TW", Chinese),
            ("en-GB", English),
            ("de-DE", English),
            ("", English),
        ] {
            assert_eq!(Language::of_locale(locale), language, "{locale}");
        }
    }
}
