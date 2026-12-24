//! Addresses in what the user has typed. Everything else in it stays as it is, letter by letter.

use std::ops::Range;

use gpui_kit::{
    base::{SelectableText, TextSelection},
    prelude::*,
    *,
};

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
    let links = links(shown);
    if links.is_empty() {
        return words.into_any_element();
    }
    let underlined = HighlightStyle {
        underline: Some(UnderlineStyle {
            thickness: HAIR,
            ..UnderlineStyle::default()
        }),
        ..HighlightStyle::default()
    };
    let words = match has_marks {
        true => words,
        false => words.highlights(links.iter().map(|link| (link.clone(), underlined))),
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
            let pressed = layout.index_for_position(event.position());
            let link = pressed
                .ok()
                .and_then(|at| links.iter().find(|link| link.contains(&at)));
            if let Some(link) = link
                && !TextSelection::has_selection(window, cx)
            {
                open_link(&text[link.clone()], cx);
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
