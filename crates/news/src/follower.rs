use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Follows something that changes. Whoever is slow gets everything that happened meanwhile at
/// once, so nothing piles up and nothing is missed.
pub struct Follower<T> {
    news: Arc<Mutex<Option<T>>>,
    bell: async_channel::Receiver<()>,
}

/// The other end of a [`Follower`], at which the news come in.
pub struct Feed<T> {
    news: Arc<Mutex<Option<T>>>,
    bell: async_channel::Sender<()>,
}

impl<T> Follower<T> {
    /// What is new since the last call, as soon as there is something. The first time this is
    /// how things are now. `None` once what is followed no longer exists, or the engine has ended.
    pub async fn next(&mut self) -> Option<T> {
        loop {
            if let Some(news) = lock(&self.news).take() {
                return Some(news);
            }
            self.bell.recv().await.ok()?;
        }
    }

    /// Like `next`, for a thread that has nothing else to do.
    pub fn next_blocking(&mut self) -> Option<T> {
        loop {
            if let Some(news) = lock(&self.news).take() {
                return Some(news);
            }
            self.bell.recv_blocking().ok()?;
        }
    }
}

impl<T> Feed<T> {
    pub fn new() -> (Self, Follower<T>) {
        let news = Arc::new(Mutex::new(None));
        let (ring, bell) = async_channel::bounded(1);
        let feed = Self {
            news: news.clone(),
            bell: ring,
        };
        (feed, Follower { news, bell })
    }

    pub fn is_followed(&self) -> bool {
        !self.bell.is_closed()
    }

    /// Adds to the news that have not been collected yet. False if nobody follows any more.
    pub fn tell(&self, add: impl FnOnce(&mut Option<T>)) -> bool {
        add(&mut lock(&self.news));
        // A bell that still rings from the last time is as good.
        let _ = self.bell.try_send(());
        self.is_followed()
    }
}

fn lock<T>(news: &Mutex<Option<T>>) -> MutexGuard<'_, Option<T>> {
    news.lock().unwrap_or_else(PoisonError::into_inner)
}
