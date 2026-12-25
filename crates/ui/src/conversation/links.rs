//! Addresses in what the user has typed. Everything else in it stays as it is, letter by letter.

use std::ops::Range;

use gpui_kit::{
    base::{SelectableText, TextSelection},
    prelude::*,
    *,
};

use mia_domain::SessionId;

use super::names::Mention;
use crate::{link::open_link, measure::HAIR};

/// Where the addresses in a text are.
pub fn links(text: &str) -> Vec<Range<usize>> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(at) = ["https://", "http://"]
        .iter()
        .filter_map(|it| text[from..].find(it))
        .min()
    {
        let begin = from + at;
        let rest = &text[begin..];
        let end =
            rest.find(|it: char| it.is_whitespace() || "<>\"，。；：！？）】」”".contains(it));
        let link = &rest[..end.unwrap_or(rest.len())];
        // What ends a sentence is no part of it.
        let link = link.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'']);
        from = begin + link.len();
        links.push(begin..from);
    }
    links
}

/// The same words, in which the addresses are underlined and can be opened. While the user looks
/// for something, only what `has_marks` for that is marked.
pub fn with_links(shown: &str, words: SelectableText, has_marks: bool) -> AnyElement {
    with_links_and_mentions(shown, words, has_marks, Vec::new(), |_, _, _, _| {})
}

/// Like [`with_links`], also underlining `@` mentions in user bubbles and opening their session
/// when pressed.
pub fn with_links_and_mentions<F>(
    shown: &str,
    words: SelectableText,
    has_marks: bool,
    mentions: Vec<Mention>,
    on_mention: F,
) -> AnyElement
where
    F: Fn(SessionId, &ClickEvent, &mut Window, &mut App) + 'static,
{
    let links = links(shown);
    if links.is_empty() && mentions.is_empty() {
        return words.into_any_element();
    }
    let underlined = HighlightStyle {
        underline: Some(UnderlineStyle {
            thickness: HAIR,
            ..UnderlineStyle::default()
        }),
        ..HighlightStyle::default()
    };
    let ranges = links
        .iter()
        .cloned()
        .chain(mentions.iter().map(|it| it.range.clone()));
    let words = match has_marks {
        true => words,
        false => words.highlights(ranges.map(|range| (range, underlined))),
    };
    // Text that can be selected does not tell where its letters are, so the same once more does.
    let measured = StyledText::new(shown.to_owned());
    let layout = measured.layout().clone();
    let text = shown.to_owned();
    div()
        .id("links")
        .test_support()
        .relative()
        .child(words)
        .child(div().absolute().inset_0().opacity(0.).child(measured))
        .on_click(move |event, window, cx| {
            if TextSelection::has_selection(window, cx) {
                return;
            }
            let Ok(at) = layout.index_for_position(event.position()) else {
                return;
            };
            if let Some(link) = links.iter().find(|link| link.contains(&at)) {
                open_link(&text[link.clone()], cx);
            } else if let Some(session) = mentions
                .iter()
                .find(|it| it.range.contains(&at))
                .and_then(|it| it.session)
            {
                on_mention(session, event, window, cx);
            }
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::links;

    #[test]
    fn an_address_ends_where_the_sentence_goes_on() {
        for (text, expected) in [
            ("no address here: https", &[][..]),
            (
                "See https://example.com/a?b=c#d.",
                &["https://example.com/a?b=c#d"],
            ),
            ("(http://localhost:3000), then", &["http://localhost:3000"]),
            (
                "看 https://example.com/路径，还有https://example.org",
                &["https://example.com/路径", "https://example.org"],
            ),
        ] {
            let found: Vec<_> = links(text).into_iter().map(|link| &text[link]).collect();
            assert_eq!(found, expected, "{text}");
        }
    }
}
