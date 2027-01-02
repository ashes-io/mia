//! What comes later: the [`Answer`] to whoever asks for something, and the news for a [`Follower`].
//!
//! The engine gives them to its own process, and the link gives the same ones to a window, which
//! can be where there is no engine.

mod answer;
mod follower;
mod session;

pub use answer::{Answer, Sender};
pub use follower::{Feed, Follower};
pub use session::{News, Page};
