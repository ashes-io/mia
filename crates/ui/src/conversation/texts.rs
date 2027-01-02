//! Formatted Markdown texts kept while they are near the screen, with live `@` mention and search
//! highlights applied over the untouched Markdown source.

use std::{collections::HashMap, hash::Hash, ops::Range, rc::Rc};

use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Subscription, Window,
    base::TextSelection,
    component::text::{RangeHighlight, RenderedText, TextViewState},
    div, transparent_black,
};
use mia_domain::{MessageId, SessionId};
use mia_language::mentions::Mention;

use super::{
    Conversation,
    find::{Part, highlight},
    general_mentions,
    prose::{Flow, prose},
};
use crate::{ActiveLanguage as _, ActivePalette as _, closeup::Place, window::entries};

/// Which text in a conversation it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextOf {
    Entry(Place),
    /// What the agent is writing, be it for the user or for itself.
    Writing,
    Message(Place, MessageId),
}

/// A Markdown text and what stands out in it: `@` mentions in blue, and any search hits.
pub struct Prose<'a> {
    pub source: &'a str,
    pub flow: Flow,
    pub mentions: Vec<Mention>,
    pub find_version: Option<usize>,
    pub found: Vec<(Range<usize>, bool)>,
    pub reveal_current: bool,
}

impl<'a> Prose<'a> {
    pub fn still(source: &'a str, mentions: Vec<Mention>) -> Self {
        Self {
            source,
            flow: Flow::Still,
            mentions,
            find_version: None,
            found: Vec::new(),
            reveal_current: false,
        }
    }
}

/// More texts than this are only kept if they were on the screen a moment ago.
const KEPT: usize = 200;
const A_MOMENT: u64 = 60;

/// Keeps parsed Markdown [`TextViewState`]s by key so selection and layout survive across frames,
/// while updating `@` mention and search highlights whenever the resolved mentions or theme change.
pub struct ProseBook<K> {
    texts: HashMap<K, Kept>,
    frame: u64,
}

impl<K> Default for ProseBook<K> {
    fn default() -> Self {
        Self {
            texts: HashMap::new(),
            frame: 0,
        }
    }
}

type MarkState = (RenderedText, Option<usize>, bool, Vec<Mention>);

struct Kept {
    source: String,
    state: Entity<TextViewState>,
    seen: u64,
    mentions: Rc<Vec<Mention>>,
    /// What it was when what was found or named in it was marked.
    marked: Option<MarkState>,
    /// A long text is formatted in the background and gets its height only then.
    _formatted: Option<Subscription>,
}

impl<K: Copy + Eq + Hash + 'static> ProseBook<K> {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        if self.texts.len() > KEPT {
            let long_ago = self.frame.saturating_sub(A_MOMENT);
            self.texts.retain(|_, text| text.seen > long_ago);
        }
    }

    /// Moves a parsed text to a new key once streaming text settles into a permanent entry.
    pub fn move_entry(&mut self, from: &K, to: K, text: &str, cx: &mut App) {
        if let Some(mut written) = self.texts.remove(from) {
            written.source = text.to_owned();
            written.marked = None;
            written
                .state
                .update(cx, |state, cx| state.set_text(text, cx));
            self.texts.insert(to, written);
        }
    }

    /// Draws `entry` as Markdown, opening `on_mention` when a clickable `@` mention is pressed
    /// without a text selection.
    pub fn draw<V: 'static>(
        &mut self,
        key: K,
        entry: Prose<'_>,
        on_parsed: impl Fn(&mut V, K, &mut Context<V>) + 'static,
        on_mention: impl Fn(SessionId, &ClickEvent, &mut Window, &mut App) + 'static,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let Prose {
            source,
            flow,
            mentions,
            find_version,
            found,
            reveal_current,
        } = entry;
        let frame = self.frame;
        let kept = self.texts.entry(key).or_insert_with(|| {
            let state = cx.new(|cx| TextViewState::markdown(source, cx));
            let formatted = (state.read(cx).is_parsing())
                .then(|| cx.observe(&state, move |view, _, cx| on_parsed(view, key, cx)));
            Kept {
                source: source.to_owned(),
                state,
                seen: frame,
                mentions: Rc::default(),
                marked: None,
                _formatted: formatted,
            }
        });
        kept.seen = frame;
        if flow == Flow::Streaming || kept.source != source {
            kept.source.clear();
            kept.source.push_str(source);
            kept.marked = None;
            kept.state
                .update(cx, |state, cx| state.set_text(source, cx));
        }
        let state = kept.state.clone();
        if flow != Flow::Streaming {
            Self::mark(
                kept,
                &state,
                mentions,
                find_version,
                found,
                reveal_current,
                cx,
            );
        }
        let mentions = kept.mentions.clone();
        let view = prose(&state, flow, cx);
        if mentions.iter().all(|it| it.session.is_none()) {
            return view.into_any_element();
        }
        div()
            .id("mentions")
            .child(view)
            .on_click(move |event, window, cx| {
                if TextSelection::has_selection(window, cx) {
                    return;
                }
                let Some(hit) = state.read(cx).source_offset_for_point(event.position()) else {
                    return;
                };
                let offset = hit.offset();
                let found = mentions
                    .iter()
                    .find(|it| it.range.start <= offset && offset <= it.range.end)
                    .and_then(|it| it.session);
                if let Some(session) = found {
                    on_mention(session, event, window, cx);
                }
            })
            .into_any_element()
    }

    fn mark(
        kept: &mut Kept,
        state: &Entity<TextViewState>,
        mentions: Vec<Mention>,
        find_version: Option<usize>,
        found: Vec<(Range<usize>, bool)>,
        reveal_current: bool,
        cx: &mut App,
    ) {
        if mentions.is_empty() && find_version.is_none() && kept.marked.is_none() {
            return;
        }
        let text = state.read(cx).rendered_text();
        let p = cx.palette();
        let key = (text.clone(), find_version, p.is_dark, mentions.clone());
        if kept.marked.as_ref() == Some(&key) {
            return;
        }
        kept.marked = Some(key);
        kept.mentions = Rc::new(mentions);
        let hit_testable = kept.mentions.iter().any(|it| it.session.is_some());
        let mut all_marks: Vec<_> = kept
            .mentions
            .iter()
            .filter_map(|mention| {
                let range = text.range_for_source(mention.range.clone())?;
                Some(RangeHighlight::new(range, transparent_black()).with_foreground(p.blue.text))
            })
            .collect();
        let mut current = None;
        for (range, is_current) in found {
            let Some(range) = text.range_for_source(range) else {
                continue;
            };
            if is_current {
                current = Some(range.clone());
            }
            all_marks.push(highlight(range, is_current, p));
        }
        let current = current.filter(|_| reveal_current);
        state.update(cx, |state, cx| {
            state.set_hit_testable(hit_testable, cx);
            // Neither can fail with ranges of the text as it is now.
            state.set_range_highlights(all_marks, cx).ok();
            if let Some(range) = current {
                state.reveal_range(range, cx).ok();
            }
        });
    }
}

impl Conversation {
    /// `@` mentions resolved against `of` (or this session's project).
    pub(super) fn mentions(&self, text: &str, cx: &App) -> Vec<Mention> {
        self.mentions_in(None, text, cx)
    }

    fn mentions_in(&self, of: Option<TextOf>, text: &str, cx: &App) -> Vec<Mention> {
        if !text.contains('@') {
            return Vec::new();
        }
        let workbench = self.desk.read(cx).workbench();
        let from_message = match of {
            Some(TextOf::Message(_, id)) => workbench
                .message(id)
                .and_then(|it| workbench.space_of(it.from))
                .and_then(|space| space.project),
            _ => None,
        };
        let project = from_message.or_else(|| {
            workbench
                .session(self.session)
                .and_then(|session| session.project)
        });
        general_mentions(text, project, workbench, *cx.language())
    }

    /// Formatted Markdown with clickable blue `@` mentions and search highlights.
    pub(super) fn prose(
        &mut self,
        of: TextOf,
        text: &str,
        flow: Flow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = match of {
            TextOf::Writing => Prose {
                source: text,
                flow,
                mentions: Vec::new(),
                find_version: None,
                found: Vec::new(),
                reveal_current: false,
            },
            TextOf::Entry(place) => self.marked_prose(of, place, Part::Words, text, flow, cx),
            TextOf::Message(place, id) => {
                self.marked_prose(of, place, Part::Message(id), text, flow, cx)
            }
        };
        let desk = self.desk.clone();
        self.texts.draw(
            of,
            entry,
            |this, of, cx| {
                this.measure_again(of, cx);
                cx.notify();
            },
            move |session, event, window, cx| {
                (entries::opens(&desk, session.into()))(event, window, cx);
            },
            cx,
        )
    }

    fn marked_prose<'a>(
        &mut self,
        of: TextOf,
        place: Place,
        part: Part,
        source: &'a str,
        flow: Flow,
        cx: &App,
    ) -> Prose<'a> {
        let mentions = self.mentions_in(Some(of), source, cx);
        let find_version = self.finding.as_ref().map(|finding| finding.version);
        let found = self.marks(place, part);
        let reveal_current = !found.is_empty() && self.take_due(place, part);
        Prose {
            source,
            flow,
            mentions,
            find_version,
            found,
            reveal_current,
        }
    }

    fn measure_again(&mut self, of: TextOf, cx: &mut Context<Self>) {
        if let TextOf::Entry(place) = of
            && let Some(row) = self.rows.of(place)
        {
            self.scroller.update(cx, |scroller, cx| {
                scroller.remeasure_items(row..row + 1, cx);
            });
        }
    }
}
