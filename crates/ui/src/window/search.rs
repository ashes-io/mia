//! Finds what the user means by the few letters they type.

use std::ops::Range;

use crate::language::is_cjk;

/// How well `query` fits something called `name`, of which `about` is known besides. `None`
/// means not at all: every word of the query has to be found somewhere.
pub fn fit(query: &str, name: &str, about: &str) -> Option<u32> {
    let (query, name, about) = (
        query.to_lowercase(),
        name.to_lowercase(),
        about.to_lowercase(),
    );
    let words = query
        .split_whitespace()
        .map(|word| in_name(word, &name).max(in_about(word, &about)));
    let words: u32 = words.sum::<Option<u32>>()?;
    let as_typed = match query.trim() {
        query if query == name => 100,
        query if name.contains(query) => 40,
        _ => 0,
    };
    Some(words + as_typed)
}

/// Where the words of the query stand in a text, from its beginning to its end.
pub fn found(query: &str, text: &str) -> Vec<Range<usize>> {
    let begins = || text.char_indices().map(|(at, _)| at);
    let words = query.split_whitespace().map(str::to_lowercase);
    let mut found: Vec<_> = words
        .filter_map(|word| begins().find_map(|at| Some(at..at + length(&word, &text[at..])?)))
        .collect();
    found.sort_by_key(|part| part.start);
    found.dedup_by(|next, part| {
        let overlaps = next.start <= part.end;
        if overlaps {
            part.end = part.end.max(next.end);
        }
        overlaps
    });
    found
}

/// How much of the text is this word in small letters, if it begins with it.
fn length(word: &str, text: &str) -> Option<usize> {
    let mut rest = word;
    for (at, letter) in text.char_indices() {
        for small in letter.to_lowercase() {
            rest = rest.strip_prefix(small)?;
        }
        if rest.is_empty() {
            return Some(at + letter.len_utf8());
        }
    }
    None
}

fn in_name(word: &str, name: &str) -> Option<u32> {
    if name.starts_with(word) {
        Some(80)
    } else if begins_a_word(word, name) {
        Some(60)
    } else if name.contains(word) {
        Some(40)
    } else {
        is_spread_over(word, name).then_some(10)
    }
}

fn in_about(word: &str, about: &str) -> Option<u32> {
    if begins_a_word(word, about) {
        Some(30)
    } else {
        about.contains(word).then_some(20)
    }
}

fn begins_a_word(word: &str, text: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let first = text[at..].chars().next();
        first.is_some_and(|first| is_word_start(before, first))
    })
}

/// Whether the letters of `word` stand in `text` in their order, each beginning a word or
/// following the one before it, as in "fdec" for "fix the decoder".
fn is_spread_over(word: &str, text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    // Where the letters so far can end.
    let mut ends: Vec<usize> = Vec::new();
    for (nth, letter) in word.chars().enumerate() {
        ends = (0..text.len())
            .filter(|&at| text[at] == letter)
            .filter(|&at| {
                let starts = is_word_start(at.checked_sub(1).map(|before| text[before]), letter);
                let follows = |&end: &usize| end + 1 == at || end < at && starts;
                if nth == 0 {
                    starts
                } else {
                    ends.iter().any(follows)
                }
            })
            .collect();
    }
    !ends.is_empty()
}

/// Chinese does not put spaces between words, so there every character may begin one.
fn is_word_start(before: Option<char>, first: char) -> bool {
    before.is_none_or(|before| !before.is_alphanumeric() || is_cjk(before) || is_cjk(first))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names that fit, best first.
    fn found<'a>(query: &str, names: &[&'a str]) -> Vec<&'a str> {
        let mut found: Vec<_> = names
            .iter()
            .filter_map(|name| Some((fit(query, name, "")?, *name)))
            .collect();
        found.sort_by_key(|(fit, _)| std::cmp::Reverse(*fit));
        found.into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn the_closer_a_name_is_to_what_was_typed_the_better_it_fits() {
        let names = [
            "Undecoded",
            "Fix the decoder",
            "Delete every cache",
            "Decoder tests",
            "Dec",
            "Release 0.9",
        ];
        assert_eq!(
            found("dec", &names),
            [
                "Dec",
                "Decoder tests",
                "Fix the decoder",
                "Undecoded",
                "Delete every cache"
            ]
        );
    }

    #[test]
    fn what_was_typed_is_found_in_a_text_in_capitals_too() {
        let parts = |query: &str, text: &'static str| -> Vec<&str> {
            let parts = super::found(query, text).into_iter();
            parts.map(|part| &text[part]).collect()
        };
        assert_eq!(parts("dec FIX", "Fix the Decoder"), ["Fix", "Dec"]);
        assert_eq!(parts("解码 流", "修复流式解码器"), ["流", "解码"]);
        assert_eq!(parts("deco coder", "The decoder"), ["decoder"]);
        assert_eq!(parts("fdec", "Fix the decoder"), [] as [&str; 0]);
        assert_eq!(parts("", "Fix"), [] as [&str; 0]);
    }

    #[test]
    fn part_of_a_chinese_name_is_enough_wherever_it_stands() {
        let names = ["补四字节表情的测试", "修复流式解码器", "发版 0.9"];
        assert_eq!(found("解码", &names), ["修复流式解码器"]);
        assert_eq!(found("表情", &names), ["补四字节表情的测试"]);
        assert_eq!(found("修解码器", &names), ["修复流式解码器"]);
        assert_eq!(found("器码", &names), [""; 0]);
    }

    #[test]
    fn capital_letters_and_the_order_of_words_do_not_matter() {
        let names = ["Fix the stream decoder", "修复 Stream 解码器"];
        assert_eq!(found("DECODER fix", &names), ["Fix the stream decoder"]);
        assert_eq!(found("解码 stream", &names), ["修复 Stream 解码器"]);
        assert_eq!(found("fix parser", &names), [""; 0]);
    }

    #[test]
    fn words_typed_as_they_stand_fit_better_than_the_same_words_apart() {
        let names = ["Test the emoji and the parser", "Parse the emoji test"];
        assert_eq!(
            found("emoji test", &names),
            ["Parse the emoji test", "Test the emoji and the parser"]
        );
    }

    #[test]
    fn letters_out_of_the_middle_of_words_fit_nothing() {
        assert_eq!(found("ecd", &["Fix the decoder"]), [""; 0]);
        assert_eq!(found("ftd", &["Fix the decoder"]), ["Fix the decoder"]);
    }

    #[test]
    fn what_is_known_besides_the_name_counts_less_than_the_name() {
        let by_name = fit("celia", "Celia", "").unwrap();
        let besides = fit("celia", "Fix the decoder", "Celia").unwrap();
        let inside = fit("elia", "Fix the decoder", "Celia").unwrap();
        assert!(by_name > besides && besides > inside);
        assert_eq!(fit("celia parser", "Fix the decoder", "Celia"), None);
        assert!(fit("celia dec", "Fix the decoder", "Celia").is_some());
    }
}
