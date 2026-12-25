use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use mia_domain::SessionId;
use serde::{Deserialize, Serialize};

use crate::{Menu, PageId, Point};

/// Something that others may want to know. An event that waits to be received is not sent again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// The pages of this session, or something about one of them, are different now.
    Pages(SessionId),
    /// A page has opened that wants to be seen. The agent of this session or another page opened it.
    Opened(SessionId, PageId),
    /// A page that someone views looks different now.
    Drawn(PageId),
    /// The agent has pressed here.
    Pressed(PageId, Point),
    /// Something on a page leads to this address, which another program would have to open. The
    /// browser does not start any.
    LedOut(PageId, String),
    /// The user has pressed the right mouse button on a page that has no menu of its own.
    Menu(PageId, Menu),
    /// The agent asks the user to do something on a page, for this reason. The agent wrote it.
    HandedOver(SessionId, PageId, String),
    /// The user has given a page back to the agent.
    HandedBack(SessionId, PageId),
    /// A page of this session has given a file, which is now here.
    Downloaded(SessionId, PathBuf),
    /// The user copied this text on a page.
    Copied(String),
    /// The browser ended without being asked to, and all pages with it.
    Died,
}

/// Everything that happens from the moment of subscribing, in order.
pub struct Events {
    receiver: async_channel::Receiver<Event>,
    waiting: Arc<Mutex<Vec<Event>>>,
}

impl Events {
    /// The next event, or `None` once no more will come.
    pub async fn next(&self) -> Option<Event> {
        let event = self.receiver.recv().await.ok()?;
        self.received(&event);
        Some(event)
    }

    /// Like `next`, for a thread that has nothing else to do.
    pub fn next_blocking(&self) -> Option<Event> {
        let event = self.receiver.recv_blocking().ok()?;
        self.received(&event);
        Some(event)
    }

    /// An event that is waiting already, without waiting for a new one.
    pub fn try_next(&self) -> Option<Event> {
        let event = self.receiver.try_recv().ok()?;
        self.received(&event);
        Some(event)
    }

    fn received(&self, event: &Event) {
        lock(&self.waiting).retain(|waiting| waiting != event);
    }
}

/// Everyone who follows the browser.
#[derive(Default)]
pub struct Followers(Mutex<Vec<Follower>>);

struct Follower {
    sender: async_channel::Sender<Event>,
    waiting: Arc<Mutex<Vec<Event>>>,
}

impl Followers {
    pub fn add(&self) -> Events {
        let (sender, receiver) = async_channel::unbounded();
        let waiting = Arc::<Mutex<_>>::default();
        lock(&self.0).push(Follower {
            sender,
            waiting: waiting.clone(),
        });
        Events { receiver, waiting }
    }

    pub fn tell(&self, event: Event) {
        lock(&self.0).retain(|follower| {
            let mut waiting = lock(&follower.waiting);
            if waiting.contains(&event) {
                return true;
            }
            waiting.push(event.clone());
            follower.sender.try_send(event.clone()).is_ok()
        });
    }
}

/// Locks a value that stays valid even if another holder panicked.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
