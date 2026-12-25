//! The formatted texts of a conversation, kept while they are near the screen.

use std::{collections::HashMap, ops::Range, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Subscription,
    base::TextSelection,
    component::text::{RangeHighlight, RenderedText, TextViewState},
    div, transparent_black,
};
use mia_domain::MessageId;

use super::{
    Conversation,
    find::{Part, highlight},
    names::{Mention, general_mentions},
    prose::{Flow, prose},
};
use crate::{ActiveLanguage as _, ActivePalette as _, closeup::Place, window::entries};

/// Which text it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextOf {
    Entry(Place),
    /// What the agent is writing, be it for the user or for itself.
    Writing,
    Message(Place, MessageId),
}

/// More texts than this are only kept if they were on the screen a moment ago.
const KEPT: usize = 200;
const A_MOMENT: u64 = 60;

/// Formatting takes time, and the state of a text holds what the user has selected in it.
#[derive(Default)]
pub struct Texts {
    texts: HashMap<TextOf, Text>,
    frame: u64,
}

type MarkState = (RenderedText, Option<usize>, bool, Vec<Range<usize>>);

struct Text {
    source: String,
    state: Entity<TextViewState>,
    seen: u64,
    mentions: Rc<Vec<Mention>>,
    /// What it was when what was found or named in it was marked.
    marked: Option<MarkState>,
    /// A long text is formatted in the background and gets its height only then.
    _formatted: Option<Subscription>,
}

impl Texts {
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        if self.texts.len() > KEPT {
            let long_ago = self.frame.saturating_sub(A_MOMENT);
            self.texts.retain(|_, text| text.seen > long_ago);
        }
    }

    /// What was being written is an entry now.
    pub fn settle(&mut self, place: Place, text: &str, cx: &mut App) {
        if let Some(mut written) = self.texts.remove(&TextOf::Writing) {
            written.source = text.to_owned();
            written.marked = None;
            written
                .state
                .update(cx, |state, cx| state.set_text(text, cx));
            self.texts.insert(TextOf::Entry(place), written);
        }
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
        general_mentions(text, project, workbench, cx.language())
    }

    /// Formatted Markdown with clickable blue `@` mentions.
    pub(super) fn prose(
        &mut self,
        of: TextOf,
        text: &str,
        flow: Flow,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let state = self.text(of, text, cx);
        let mentions = self
            .texts
            .texts
            .get(&of)
            .map(|kept| kept.mentions.clone())
            .unwrap_or_default();
        let view = prose(&state, flow, cx);
        if mentions.is_empty() {
            return view.into_any_element();
        }
        let desk = self.desk.clone();
        let state = state.clone();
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
                    (entries::opens(&desk, session.into()))(event, window, cx);
                }
            })
            .into_any_element()
    }

    /// The formatted text, brought up to date.
    pub(super) fn text(
        &mut self,
        of: TextOf,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Entity<TextViewState> {
        let frame = self.texts.frame;
        let kept = self.texts.texts.entry(of).or_insert_with(|| {
            let state = cx.new(|cx| TextViewState::markdown(text, cx));
            let formatted = (state.read(cx).is_parsing())
                .then(|| cx.observe(&state, move |this, _, cx| this.measure_again(of, cx)));
            Text {
                source: text.to_owned(),
                state,
                seen: frame,
                mentions: Rc::default(),
                marked: None,
                _formatted: formatted,
            }
        });
        kept.seen = frame;
        let state = kept.state.clone();
        if of == TextOf::Writing || kept.source != text {
            kept.source.clear();
            kept.source.push_str(text);
            kept.marked = None;
            state.update(cx, |state, cx| state.set_text(text, cx));
        }
        self.mark(of, text, &state, cx);
        state
    }

    /// Marks `@` names in blue and what the user looks for.
    fn mark(
        &mut self,
        of: TextOf,
        source: &str,
        state: &Entity<TextViewState>,
        cx: &mut Context<Self>,
    ) {
        let (place, part) = match of {
            TextOf::Entry(place) => (place, Part::Words),
            TextOf::Message(place, id) => (place, Part::Message(id)),
            TextOf::Writing => return,
        };
        let mentions = self.mentions_in(Some(of), source, cx);
        let version = self.finding.as_ref().map(|finding| finding.version);
        if mentions.is_empty()
            && version.is_none()
            && self
                .texts
                .texts
                .get(&of)
                .is_some_and(|it| it.marked.is_none())
        {
            return;
        }
        let text = state.read(cx).rendered_text();
        let p = cx.palette();
        let ranges: Vec<_> = mentions.iter().map(|it| it.range.clone()).collect();
        let key = (text.clone(), version, p.is_dark, ranges);
        let Some(kept) = self.texts.texts.get_mut(&of) else {
            return;
        };
        if kept.marked.as_ref() == Some(&key) {
            return;
        }
        kept.marked = Some(key);
        kept.mentions = Rc::new(mentions);
        let hit_testable = !kept.mentions.is_empty();
        let mut all_marks: Vec<_> = kept
            .mentions
            .iter()
            .filter_map(|mention| {
                let range = text.range_for_source(mention.range.clone())?;
                Some(RangeHighlight::new(range, transparent_black()).with_foreground(p.blue.text))
            })
            .collect();
        let mut current = None;
        for (range, is_current) in self.marks(place, part) {
            let Some(range) = text.range_for_source(range) else {
                continue;
            };
            if is_current {
                current = Some(range.clone());
            }
            all_marks.push(highlight(range, is_current, p));
        }
        let current = current.filter(|_| self.take_due(place, part));
        state.update(cx, |state, cx| {
            state.set_hit_testable(hit_testable, cx);
            // Neither can fail with ranges of the text as it is now.
            state.set_range_highlights(all_marks, cx).ok();
            if let Some(range) = current {
                state.reveal_range(range, cx).ok();
            }
        });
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
