//! The formatted texts of a conversation, kept while they are near the screen.

use std::collections::HashMap;

use gpui_kit::{
    App, AppContext as _, Context, Entity, Subscription,
    component::text::{RenderedText, TextViewState},
};
use mia_domain::MessageId;

use super::{
    Conversation,
    find::{Part, highlight},
};
use crate::{ActivePalette as _, closeup::Place};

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

struct Text {
    state: Entity<TextViewState>,
    seen: u64,
    /// What it was when what was found in it was marked, and what that was.
    marked: Option<(RenderedText, usize)>,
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
        if let Some(written) = self.texts.remove(&TextOf::Writing) {
            written
                .state
                .update(cx, |state, cx| state.set_text(text, cx));
            self.texts.insert(TextOf::Entry(place), written);
        }
    }
}

impl Conversation {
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
                state,
                seen: frame,
                marked: None,
                _formatted: formatted,
            }
        });
        kept.seen = frame;
        let state = kept.state.clone();
        if of == TextOf::Writing {
            state.update(cx, |state, cx| state.set_text(text, cx));
        }
        self.mark(of, &state, cx);
        state
    }

    /// Marks what the user looks for.
    fn mark(&mut self, of: TextOf, state: &Entity<TextViewState>, cx: &mut Context<Self>) {
        let (place, part) = match of {
            TextOf::Entry(place) => (place, Part::Words),
            TextOf::Message(place, id) => (place, Part::Message(id)),
            TextOf::Writing => return,
        };
        let text = state.read(cx).rendered_text();
        let version = self.finding.as_ref().map(|finding| finding.version);
        let version = version.map(|version| (text.clone(), version));
        let Some(kept) = self.texts.texts.get_mut(&of) else {
            return;
        };
        if kept.marked == version {
            return;
        }
        kept.marked = version;
        let mut current = None;
        let p = cx.palette();
        let marks = self.marks(place, part).into_iter();
        let marks: Vec<_> = marks
            .filter_map(|(range, is_current)| {
                let range = text.range_for_source(range)?;
                if is_current {
                    current = Some(range.clone());
                }
                Some(highlight(range, is_current, p))
            })
            .collect();
        let current = current.filter(|_| self.take_due(place, part));
        state.update(cx, |state, cx| {
            // Neither can fail with ranges of the text as it is now.
            state.set_range_highlights(marks, cx).ok();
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
