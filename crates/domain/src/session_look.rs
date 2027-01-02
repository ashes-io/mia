use crate::{Event, Live, rows::Place};

static EMPTY_LIVE: Live = Live {
    writing: None,
    running: Vec::new(),
    inquiries: Vec::new(),
    retrying: None,
    steps: Vec::new(),
    context: None,
    commands: Vec::new(),
};

/// Borrowed transcript and live state known for one session.
#[derive(Clone, Copy, Debug)]
pub struct SessionLook<'a> {
    /// The place of the first of the events.
    pub first: Place,
    pub events: &'a [Event],
    pub live: &'a Live,
}

impl<'a> SessionLook<'a> {
    /// A transcript that is known from its beginning.
    pub fn new(events: &'a [Event], live: &'a Live) -> Self {
        Self {
            first: 0,
            events,
            live,
        }
    }

    /// The same where nothing goes on.
    pub fn from_events(events: &'a [Event]) -> Self {
        Self::new(events, &EMPTY_LIVE)
    }

    /// A look at `events` of which the first one has this place.
    pub fn with_first(first: Place, events: &'a [Event], live: &'a Live) -> Self {
        Self {
            first,
            events,
            live,
        }
    }

    /// What stands there in the transcript, as far as it is known.
    pub fn event(&self, place: Place) -> Option<&'a Event> {
        self.events.get(usize::try_from(place - self.first).ok()?)
    }
}
