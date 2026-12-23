//! What is known of one session while somebody looks at it closely.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{App, Context, EventEmitter, Task};
use mia_domain::{Event, Inquiry, InquiryId, Live, Refused};
use mia_terminal::Terminal;

/// What is new in a session. The first news say how things are.
#[derive(Default)]
pub struct News {
    /// Entries to add to the transcript, or at first the last ones there are.
    pub excerpt: Excerpt,
    pub live: Live,
    /// The agent's own interface, while it runs in Terminal mode.
    pub terminal: Option<Arc<Terminal>>,
}

/// Part of a transcript, oldest entry first.
#[derive(Default)]
pub struct Excerpt {
    pub events: Vec<Event>,
    /// Loads the entries before these, if there are any.
    pub earlier: Option<Earlier>,
}

/// Loads part of a transcript. It can fail, and can then be tried again.
pub type Earlier = Box<dyn Fn(&mut App) -> Task<Result<Excerpt, Refused>>>;

/// Where an entry stands in its transcript, counted from the first one that was known here.
/// Earlier ones that are loaded later have places below zero, so the others keep theirs.
pub type Place = isize;

/// One session as it is now, and as much of its transcript as was needed so far.
#[derive(Default)]
pub struct Closeup {
    events: Vec<Event>,
    first: Place,
    before: Before,
    live: Live,
    /// When the agent will ask its model again.
    retries_at: Option<Instant>,
    /// When each tool that runs was first seen, by the name of its call. Nobody knows how long
    /// those have been running that are there already when somebody begins to look.
    seen_running: HashMap<String, Option<Instant>>,
    terminal: Option<Arc<Terminal>>,
    begun: bool,
}

/// What comes before the entries that are known.
#[derive(Default)]
enum Before {
    #[default]
    Nothing,
    More(Earlier),
    Loading {
        _task: Task<()>,
    },
    /// What went wrong the last time.
    Failed(Earlier, Refused),
}

/// What has changed in a [`Closeup`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// So many entries were added at the end, and what goes on may be different.
    News(usize),
    /// So many entries were added at the beginning.
    Earlier(usize),
    /// Earlier entries could not be loaded.
    Failed,
    /// The agent asks something else than before, or nothing any more.
    Inquiries,
}

impl EventEmitter<Change> for Closeup {}

impl Closeup {
    /// Takes in what is new.
    pub fn hear(&mut self, news: News, cx: &mut Context<Self>) {
        let News {
            excerpt,
            live,
            terminal,
        } = news;
        let now = cx.background_executor().now();
        let seen = self.begun.then_some(now);
        self.seen_running
            .retain(|call, _| live.running.iter().any(|it| it.call.id == *call));
        for running in &live.running {
            let call = running.call.id.clone();
            self.seen_running.entry(call).or_insert(seen);
        }
        if !self.begun {
            self.begun = true;
            self.before = excerpt.earlier.map_or(Before::Nothing, Before::More);
        }
        let added = excerpt.events.len();
        self.events.extend(excerpt.events);
        let asks_the_same = self.live.inquiries == live.inquiries;
        if self.live.retrying != live.retrying {
            let delay = live.retrying.as_ref().and_then(|retry| retry.delay);
            self.retries_at = delay.map(|delay| now + delay);
        }
        self.live = live;
        self.terminal = terminal;
        cx.emit(Change::News(added));
        if !asks_the_same {
            cx.emit(Change::Inquiries);
        }
        cx.notify();
    }

    /// Loads what comes before the entries that are known, unless that is under way or there is
    /// nothing more.
    pub fn load_earlier(&mut self, cx: &mut Context<Self>) {
        let earlier = match std::mem::take(&mut self.before) {
            Before::More(earlier) | Before::Failed(earlier, _) => earlier,
            before => return self.before = before,
        };
        let loading = earlier(cx);
        let task = cx.spawn(async move |closeup, cx| {
            let loaded = loading.await;
            closeup
                .update(cx, |closeup, cx| closeup.loaded(loaded, earlier, cx))
                .ok();
        });
        self.before = Before::Loading { _task: task };
    }

    fn loaded(
        &mut self,
        loaded: Result<Excerpt, Refused>,
        earlier: Earlier,
        cx: &mut Context<Self>,
    ) {
        match loaded {
            Ok(Excerpt { events, earlier }) => {
                let added = events.len();
                self.first -= added as Place;
                self.events.splice(0..0, events);
                self.before = earlier.map_or(Before::Nothing, Before::More);
                cx.emit(Change::Earlier(added));
            }
            Err(error) => {
                self.before = Before::Failed(earlier, error);
                cx.emit(Change::Failed);
            }
        }
        cx.notify();
    }

    /// Whether anything is known yet.
    pub fn has_begun(&self) -> bool {
        self.begun
    }

    /// Whether the transcript is known from its beginning.
    pub fn is_whole(&self) -> bool {
        self.begun && matches!(self.before, Before::Nothing)
    }

    /// Why earlier entries could not be loaded.
    pub fn failure(&self) -> Option<&Refused> {
        match &self.before {
            Before::Failed(_, error) => Some(error),
            _ => None,
        }
    }

    /// Everything known of the transcript, with its places.
    pub fn events(&self) -> impl DoubleEndedIterator<Item = (Place, &Event)> + ExactSizeIterator {
        let first = self.first;
        self.events
            .iter()
            .enumerate()
            .map(move |(nth, event)| (first + nth as Place, event))
    }

    pub fn event(&self, place: Place) -> Option<&Event> {
        self.events.get(usize::try_from(place - self.first).ok()?)
    }

    pub fn live(&self) -> &Live {
        &self.live
    }

    /// How long it takes until the agent asks its model again, if it says so.
    pub fn retries_in(&self, now: Instant) -> Option<Duration> {
        Some(self.retries_at?.saturating_duration_since(now))
    }

    /// How long a tool has been running, where that is known.
    pub fn runs_for(&self, call: &str, now: Instant) -> Option<Duration> {
        let seen = (*self.seen_running.get(call)?)?;
        Some(now.saturating_duration_since(seen))
    }

    /// What the agent asks, if it still does.
    pub fn inquiry(&self, id: &InquiryId) -> Option<&Inquiry> {
        self.live.inquiries.iter().find(|inquiry| inquiry.id == *id)
    }

    pub fn terminal(&self) -> Option<&Arc<Terminal>> {
        self.terminal.as_ref()
    }
}
