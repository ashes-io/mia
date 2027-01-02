//! Addresses and names in what the user has typed. Everything else in it stays as it is, letter by
//! letter.

use gpui_kit::{
    base::{SelectableText, TextSelection},
    prelude::*,
    *,
};
use mia_domain::SessionId;
use mia_language::mentions::{Mention, links};

use crate::{link::open_link, measure::HAIR};

/// The same words, in which addresses and `@` mentions are underlined and open when pressed.
/// While the user looks for something, only what `has_marks` for that is marked.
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
    let mut ranges: Vec<_> = links
        .iter()
        .cloned()
        .chain(mentions.iter().map(|it| it.range.clone()))
        .collect();
    ranges.sort_by_key(|range| range.start);
    let words = match has_marks {
        true => words,
        false => words.highlights(ranges.into_iter().map(|range| (range, underlined))),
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
