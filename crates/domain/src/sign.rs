//! The signs for how things stand. This is the one place that says which state has which sign.

use crate::{ItemState, Outcome, Presence, RunResult, ToolEnd};

/// How something stands, as it is shown at a glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    AtWork,
    /// Waits for the user.
    NeedsYou,
    /// Waits for others, or for a time.
    Waiting,
    Planned,
    Done,
    Failed,
    Stopped,
    Unknown,
    /// It has come to an end, and the user has not looked since.
    News,
}

impl Sign {
    /// Each of them once.
    pub const ALL: [Self; 9] = [
        Self::AtWork,
        Self::NeedsYou,
        Self::Waiting,
        Self::Planned,
        Self::Done,
        Self::Failed,
        Self::Stopped,
        Self::Unknown,
        Self::News,
    ];

    /// Whoever rests has none.
    pub fn of(presence: Presence) -> Option<Self> {
        Some(match presence {
            Presence::Idle => return None,
            Presence::Paused => Self::Stopped,
            Presence::Waiting => Self::Waiting,
            Presence::Unknown => Self::Unknown,
            Presence::Working => Self::AtWork,
            Presence::Failed => Self::Failed,
            Presence::NeedsYou => Self::NeedsYou,
        })
    }
}

impl From<&ItemState> for Sign {
    fn from(state: &ItemState) -> Self {
        match state {
            ItemState::Planned => Self::Planned,
            ItemState::InProgress => Self::AtWork,
            ItemState::Waiting { .. } => Self::Waiting,
            ItemState::NeedsYou(_) => Self::NeedsYou,
            ItemState::Done => Self::Done,
            ItemState::Canceled => Self::Stopped,
        }
    }
}

impl From<&RunResult> for Sign {
    fn from(result: &RunResult) -> Self {
        match result {
            RunResult::Checking | RunResult::Started(_) => Self::AtWork,
            RunResult::Waiting(_) => Self::Waiting,
            RunResult::Ended { outcome, .. } => match outcome {
                Outcome::Completed => Self::Done,
                Outcome::Interrupted => Self::Stopped,
                Outcome::Failed { .. } => Self::Failed,
            },
            RunResult::Missed | RunResult::Skipped => Self::Stopped,
            RunResult::Failed(_) => Self::Failed,
        }
    }
}

/// How a step stands, which has no end while it runs.
impl From<Option<ToolEnd>> for Sign {
    fn from(end: Option<ToolEnd>) -> Self {
        match end {
            None => Self::AtWork,
            Some(ToolEnd::Succeeded) => Self::Done,
            Some(ToolEnd::Failed) => Self::Failed,
            Some(ToolEnd::Denied | ToolEnd::Canceled) => Self::Stopped,
        }
    }
}
