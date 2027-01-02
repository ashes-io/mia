use std::sync::Arc;

use mia_domain::{Event, Live, Position};
use mia_terminal::Terminal;
use serde::{Deserialize, Serialize};

/// What is new in a session. The first news say how things are.
#[derive(Default)]
pub struct News {
    /// New entries of the transcript, or the last ones there are, oldest first.
    pub events: Vec<Event>,
    /// Where the entries before the first ones end, to ask for a [`Page`] of them.
    pub earlier: Option<Position>,
    pub live: Live,
    /// The agent's own interface, while it runs in Terminal mode.
    pub terminal: Option<Arc<Terminal>>,
}

/// Part of a transcript, oldest entry first.
#[derive(Debug, Serialize, Deserialize)]
pub struct Page {
    pub events: Vec<Event>,
    /// Where the page before this one ends, if there is one.
    pub earlier: Option<Position>,
}
