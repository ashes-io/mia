//! What becomes of what the service says about a question.

use mia_domain::Refused;
use mia_engine::{Feed, Follower};
use serde::de::DeserializeOwned;

pub trait Hearing: Send {
    /// Takes in what the service says. False if whoever has asked is no longer interested.
    fn hear(&mut self, said: &[u8]) -> bool;

    /// The question gets no answer, for this reason or because the service is gone.
    fn refuse(&mut self, why: Option<Refused>);

    fn is_wanted(&self) -> bool;
}

/// Waits for one answer.
pub struct Once<T> {
    pub sender: async_channel::Sender<Result<T, Refused>>,
    /// The answer if the service is gone before it has given one.
    pub lost: Refused,
}

impl<T: DeserializeOwned + Send> Hearing for Once<T> {
    fn hear(&mut self, said: &[u8]) -> bool {
        let said = serde_json::from_slice(said);
        let _ = self.sender.try_send(said.unwrap_or(Err(Refused::Unknown)));
        false
    }

    fn refuse(&mut self, why: Option<Refused>) {
        let why = why.unwrap_or_else(|| self.lost.clone());
        let _ = self.sender.try_send(Err(why));
    }

    fn is_wanted(&self) -> bool {
        // Even if nobody waits for it, a deed is under way.
        true
    }
}

/// Goes on as long as somebody follows.
pub struct Again<T> {
    feed: Feed<T>,
    hear: Box<Hear<T>>,
}

/// Takes in what the service says and passes on what is new. False if that makes no sense, or if
/// nobody follows any more.
type Hear<T> = dyn FnMut(&[u8], &Feed<T>) -> bool + Send;

impl<T> Again<T> {
    pub fn new(hear: impl FnMut(&[u8], &Feed<T>) -> bool + Send + 'static) -> (Self, Follower<T>) {
        let (feed, follower) = Feed::new();
        let hear = Box::new(hear);
        (Self { feed, hear }, follower)
    }
}

impl<T: Send> Hearing for Again<T> {
    fn hear(&mut self, said: &[u8]) -> bool {
        (self.hear)(said, &self.feed)
    }

    fn refuse(&mut self, _: Option<Refused>) {}

    fn is_wanted(&self) -> bool {
        self.feed.is_followed()
    }
}
