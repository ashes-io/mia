use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mia_browser::{Fetch, Fetched, Programs};
use mia_domain::Refused;
use mia_engine::{Feed, Follower};

use crate::frames::Number;

/// The download of a browser, which all windows share. It goes on when a window is lost, and ends
/// when the last one that follows it has had enough.
#[derive(Default)]
pub struct Download(Mutex<Arc<Mutex<State>>>);

/// Each download has one of its own, so nothing that is said late gets into the next one.
#[derive(Default)]
struct State {
    /// `None` before it has begun and once it is over.
    fetch: Option<Fetch>,
    last: Option<Fetched>,
    followers: Vec<(Who, Feed<Result<Fetched, Refused>>)>,
}

/// A window, and the number under which it follows.
type Who = (u64, Number);

impl Download {
    /// Begins it, unless it is under way.
    pub fn follow(&self, who: Who, programs: &Programs) -> Follower<Result<Fetched, Refused>> {
        let (feed, follower) = Feed::new();
        let all = lock(&self.0);
        let mut state = lock(&all);
        if let Some(last) = &state.last {
            feed.tell(|news| *news = Some(Ok(last.clone())));
        }
        state.followers.push((who, feed));
        if state.fetch.is_none() {
            let all = Arc::downgrade(&all);
            state.fetch = Some(programs.download(move |fetched| {
                if let Some(state) = all.upgrade() {
                    lock(&state).tell(fetched);
                }
            }));
        }
        follower
    }

    /// Somebody has had enough, and has not just been lost.
    pub fn leave(&self, who: Who) {
        let mut all = lock(&self.0);
        let is_over = {
            let followers = &mut lock(&all).followers;
            let was_there = followers.iter().any(|(it, _)| *it == who);
            followers.retain(|(it, feed)| *it != who && feed.is_followed());
            was_there && followers.is_empty()
        };
        if is_over {
            *all = Arc::default();
        }
    }
}

impl State {
    fn tell(&mut self, fetched: Fetched) {
        for (_, feed) in &self.followers {
            feed.tell(|news| *news = Some(Ok(fetched.clone())));
        }
        if let Fetched::Done(_) = fetched {
            *self = Self::default();
        } else {
            self.last = Some(fetched);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
