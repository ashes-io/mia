//! A turn that is over: one line, which opens to everything that was done in it.

use gpui_kit::{base::TextSelection, component::tooltip::Tooltip, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{Entry, rows::Turn};
use mia_language::work::{Counted, capitalized};

use super::{
    Conversation,
    steps::{chevron, line},
};
use crate::{ActiveLanguage as _, closeup::Place, pt};

impl Conversation {
    /// Whether a turn that ends now may fold. Nothing moves under somebody who reads or selects.
    pub(super) fn may_fold(&self, window: &mut Window, cx: &mut App) -> bool {
        let scroller = self.scroller.read(cx);
        let is_at_end = scroller.item_count() == 0 || scroller.is_following_tail();
        is_at_end && !TextSelection::has_selection(window, cx)
    }

    pub(super) fn turn(&self, nth: usize, turn: &Turn, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let is_open = turn.is_open();
        let time = self
            .time_of(turn, cx)
            .and_then(|(began, end)| l.lasted(end.duration_since(began)));
        let closeup = self.closeup.read(cx);
        let entries = turn
            .places()
            .filter_map(|place| Some(&closeup.event(place)?.entry));
        let work = l.work(entries.filter_map(Counted::of));
        // Nobody may know how long it took, or it was less than a second.
        let words: SharedString = match (time, &*work) {
            (None, "") => l.turn_without_a_trace().into(),
            (None, work) => capitalized(work).into(),
            (Some(time), "") => l.turn_took(&time).into(),
            (Some(time), work) => l.turn_took_for(&time, work).into(),
        };
        let used = match closeup.event(turn.end() + 1).map(|event| &event.entry) {
            Some(Entry::Ended { usage, .. }) => *usage,
            _ => None,
        };
        let used = used.map(|usage| l.tokens(usage.input + usage.output));
        line("turn", words.clone(), is_open, cx)
            .mx(pt(-6.))
            .when_some(used, |line, used| {
                line.tooltip(move |window, cx| Tooltip::new(used.clone()).build(window, cx))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_turn(nth, cx)))
            .child(chevron(is_open, cx))
            .child(div().min_w_0().truncate().child(words))
            .into_any_element()
    }

    /// Opens a turn, or folds it again.
    pub(super) fn toggle_turn(&mut self, nth: usize, cx: &mut Context<Self>) {
        let (before, after) = self.rows.toggle(nth);
        self.scroller.update(cx, |scroller, cx| {
            scroller.splice(nth + 1..nth + 1 + before, after, cx);
            scroller.remeasure_items(nth..nth + 1, cx);
        });
        self.on_screen.borrow_mut().clear();
        cx.notify();
    }

    /// When the agent was spoken to, and when it was done or somebody else spoke.
    fn time_of(&self, turn: &Turn, cx: &App) -> Option<(Timestamp, Timestamp)> {
        let closeup = self.closeup.read(cx);
        let at = |place: Place| closeup.event(place);
        let began = at(turn.begin().checked_sub(1)?)?;
        let is_word = matches!(
            began.entry,
            Entry::User(_) | Entry::Messages(_) | Entry::Woken { .. }
        );
        let end = at(turn.end() + 1)?;
        is_word.then_some((began.at, end.at))
    }
}
