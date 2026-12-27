//! The window changes to a language that looks strange, whatever is open. What reads like English
//! then is made up by the scenes, or does not come from the catalogues.

extern crate gpui_kit as gpui;

#[path = "../examples/window/main.rs"]
#[allow(dead_code, reason = "pictures are taken elsewhere")]
mod window;

use std::collections::BTreeSet;

use gpui_kit::{component::ThemeMode, platform, test::TestQueryExt as _};
use mia_ui::{Language, choose_language};

/// What is called the same in every language, and what CLDR says and no catalogue.
const NAMES: &str = "Mia mia English Cron Gemini AM PM Mon Tue Wed Thu Fri Sat Sun \
                     Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec \
                     Monday Tuesday Wednesday Thursday Friday Saturday Sunday \
                     Ctrl Alt Shift Super Enter Escape Tab and k M";

/// Code examples, protocol names and offline system errors that stand as they are.
const LITERALS: &[&str] = &[
    "OpenAI Chat Completions",
    "OpenAI Responses",
    "Anthropic Messages",
    "https://api.example.com/v1",
    "git fetch && ! git diff --quiet HEAD @{upstream}",
    "my-agent",
    "API_KEY",
    "/home/you/project",
    "usr/bin/claude",
    "usr/bin/codex",
    "anthropic ANTHROPIC openai OPENAI google-gemini GOOGLE-GEMINI openrouter OPENROUTER ollama OLLAMA",
    "Connection refused (os error",
];

#[test]
fn all_that_is_open_changes_its_language() {
    let made_up = [
        include_str!("../examples/window/browsing.rs"),
        include_str!("../examples/window/scenes.rs"),
        include_str!("sample/automations.rs"),
        include_str!("sample/backstage.rs"),
        include_str!("sample/browser.rs"),
        include_str!("sample/cast.rs"),
        include_str!("sample/changes.rs"),
        include_str!("sample/exchanges.rs"),
        include_str!("sample/missions.rs"),
        include_str!("sample/mod.rs"),
        include_str!("sample/models.rs"),
        include_str!("sample/pictures.rs"),
        include_str!("sample/talks.rs"),
        include_str!("../../models/src/presets.rs"),
        // What an identity or habit prompt says when a bot is created stays in verbatim English.
        include_str!("../src/bot/templates.rs"),
        include_str!("../../domain/src/template.rs"),
        include_str!("../../language/catalogues/en/templates.ftl"),
    ];
    // As the compiler joins the lines of a long text, and as Markdown is read without its marks.
    let raw = made_up
        .concat()
        .replace("\\\n", "")
        .replace("\\n", "\n")
        .replace("\\\"", "\"");
    let plain = without_markdown(&raw);
    let ascii: String = plain
        .chars()
        .map(|it| if it.is_ascii() { it } else { ' ' })
        .collect();
    let made_up = [
        collapse(&raw),
        collapse(&plain),
        collapse(&ascii),
        LITERALS.join(" "),
    ]
    .join(" ");
    let names: Vec<_> = NAMES.split(' ').collect();
    let is_name = |word: &str| {
        word.is_empty()
            || names.contains(&word)
            || (word.len() == 1 && word.chars().all(|it| it.is_ascii_uppercase()))
    };
    let is_piece_known = |piece: &str| {
        let trimmed = piece.trim_matches(|it: char| !it.is_ascii_alphanumeric());
        if !trimmed.chars().any(|it| it.is_ascii_alphabetic()) {
            return true;
        }
        let alpha = trimmed.trim_matches(|it: char| !it.is_ascii_alphabetic());
        let plain = collapse(trimmed);
        let alpha = collapse(alpha);
        made_up.contains(&plain)
            || made_up.contains(&alpha)
            || made_up.contains(&with_placeholder(&alpha))
            || made_up.contains(&without_numbers(&alpha))
            || alpha
                .split(|it: char| !it.is_ascii_alphabetic())
                .all(is_name)
    };
    let is_known =
        |words: &str| is_piece_known(words) || split_parts(words).into_iter().all(is_piece_known);

    let text = platform::current_platform(true).text_system();
    let mut forgotten = BTreeSet::new();
    for scene in window::scenes() {
        let size = (1400., 860.);
        let (mut cx, opened) =
            window::open(scene, size, ThemeMode::Light, Language::EN, text.clone());
        let strange = mia_language::Language::PSEUDO.into();
        cx.update(|cx| choose_language(Some(strange), cx));
        window::settle(opened, &mut cx);
        let shown = cx.update_window(opened, |_, window, _| window.elements());
        let shown = shown.expect("the window is open");
        let texts = shown
            .iter()
            .flat_map(|it| [it.label(), it.description(), it.placeholder()]);
        for text in texts.flatten() {
            // The letters of the strange language are none of ASCII.
            let plain = text.split(|it: char| !it.is_ascii());
            let words = plain.map(|it| it.trim_matches(|it: char| !it.is_ascii_alphanumeric()));
            let forgets =
                words.filter(|it| it.chars().any(|ch| ch.is_ascii_alphabetic()) && !is_known(it));
            forgotten.extend(forgets.map(|it| format!("{}: {it}", scene.name)));
        }
    }
    assert!(forgotten.is_empty(), "{forgotten:#?}");
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drops `*`, `` ` ``, `#`, `|` and `(url)` after `[text]` so rendered Markdown matches its source.
fn without_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '*' | '`' | '#' => {}
            '|' => out.push(' '),
            '[' => {}
            ']' if chars.peek() == Some(&'(') => {
                chars.next();
                for inner in chars.by_ref() {
                    if inner == ')' {
                        break;
                    }
                }
            }
            ']' => {}
            other => out.push(other),
        }
    }
    out
}

/// Replaces each run of digits with `{}` for `format!("Note {} …")` strings in the samples.
fn with_placeholder(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_digits = false;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            if !in_digits {
                out.push_str("{}");
                in_digits = true;
            }
        } else {
            in_digits = false;
            out.push(ch);
        }
    }
    out
}

fn without_numbers(text: &str) -> String {
    let stripped: String = text
        .chars()
        .map(|ch| {
            if ch.is_ascii_digit() || ch == '.' {
                ' '
            } else {
                ch
            }
        })
        .collect();
    collapse(&stripped)
}

/// Splits composite labels (`"Celia (Engineer)"`, `"Opus, high"`, `"Iris: …"`, `"A and B"`).
fn split_parts(words: &str) -> Vec<&str> {
    let mut parts = vec![words];
    for delimiter in ["\n", ", ", ": ", "(", ")", " and ", "/"] {
        parts = parts
            .into_iter()
            .flat_map(|part| part.split(delimiter))
            .collect();
    }
    parts
}
