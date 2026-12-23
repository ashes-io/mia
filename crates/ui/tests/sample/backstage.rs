//! The mia behind the window, as a test or a picture needs it.

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use gpui_kit::{App, Task, WeakEntity};
use mia_domain::{Command, Event, Live, Refused, SessionId};
use mia_ui::{Closeup, Earlier, Excerpt, Host, News};

/// How many entries of a transcript are known at first, and how many come with each step back.
pub const PAGE: usize = 100;

/// How long it takes to go back.
pub const LOADING: Duration = Duration::from_millis(40);

/// What is said in a session, and what goes on there.
#[derive(Clone, Default)]
pub struct Talk {
    pub events: Vec<Event>,
    pub live: Live,
}

/// Tells the window what goes on in the sessions, and notes what the user wants done.
#[derive(Clone, Default)]
pub struct Backstage {
    pub sent: Rc<RefCell<Vec<Command>>>,
    /// Why nothing is done that the user wants, unless it is.
    pub refuses: Rc<RefCell<Option<Refused>>>,
    talks: Rc<RefCell<HashMap<SessionId, Talk>>>,
    watched: Rc<RefCell<HashMap<SessionId, WeakEntity<Closeup>>>>,
}

impl Backstage {
    pub fn with(talks: impl IntoIterator<Item = (SessionId, Talk)>) -> Self {
        let backstage = Self::default();
        backstage.talks.borrow_mut().extend(talks);
        backstage
    }

    /// Something goes on in a session.
    pub fn tell(&self, session: SessionId, events: Vec<Event>, live: Live, cx: &mut App) {
        let mut talks = self.talks.borrow_mut();
        let talk = talks.entry(session).or_default();
        talk.events.extend(events.iter().cloned());
        talk.live = live.clone();
        drop(talks);
        let watched = self.watched.borrow().get(&session).cloned();
        if let Some(closeup) = watched {
            let news = News {
                excerpt: Excerpt {
                    events,
                    earlier: None,
                },
                live,
                terminal: None,
            };
            closeup
                .update(cx, |closeup, cx| closeup.hear(news, cx))
                .ok();
        }
    }
}

impl Host for Backstage {
    fn send(&self, command: Command, _: &mut App) -> Task<Result<(), Refused>> {
        self.sent.borrow_mut().push(command);
        Task::ready(self.refuses.borrow().clone().map_or(Ok(()), Err))
    }

    fn watch(&self, session: SessionId, closeup: WeakEntity<Closeup>, cx: &mut App) -> Task<()> {
        let talk = self.talks.borrow().get(&session).cloned();
        self.watched.borrow_mut().insert(session, closeup.clone());
        let Talk { events, live } = talk.unwrap_or_default();
        let count = events.len();
        let news = News {
            excerpt: page(events.into(), count, self.refuses.clone()),
            live,
            terminal: None,
        };
        cx.spawn(async move |cx| {
            closeup
                .update(cx, |closeup, cx| closeup.hear(news, cx))
                .ok();
        })
    }
}

fn page(events: Rc<[Event]>, end: usize, refuses: Rc<RefCell<Option<Refused>>>) -> Excerpt {
    let start = end.saturating_sub(PAGE);
    let shown = events[start..end].to_vec();
    let earlier = (start > 0).then(|| -> Earlier {
        Box::new(move |cx| {
            let (events, refuses) = (events.clone(), refuses.clone());
            cx.spawn(async move |cx| {
                cx.background_executor().timer(LOADING).await;
                match refuses.borrow().clone() {
                    Some(refused) => Err(refused),
                    None => Ok(page(events, start, refuses.clone())),
                }
            })
        })
    });
    Excerpt {
        events: shown,
        earlier,
    }
}
