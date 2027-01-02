//! Kinds of work. This is the one place that says what belongs to which.

use crate::{Act, ItemState, ToolKind};

/// What kind of work something is, whether a tool does it or an act in mia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkKind {
    Reading,
    Searching,
    Changing,
    Running,
    /// Opens a page.
    Browsing,
    /// Uses a tool of which nothing more is known.
    Other,
    /// Considers what to do.
    Thinking,
    /// Begins an item, or notes one down.
    Item,
    /// Gives a task to somebody.
    HandingOver,
    Automation,
    /// Asks the user.
    Asking,
}

impl WorkKind {
    /// Each of them once.
    pub const ALL: [Self; 11] = [
        Self::Reading,
        Self::Searching,
        Self::Changing,
        Self::Running,
        Self::Browsing,
        Self::Other,
        Self::Thinking,
        Self::Item,
        Self::HandingOver,
        Self::Automation,
        Self::Asking,
    ];
}

impl From<ToolKind> for WorkKind {
    fn from(kind: ToolKind) -> Self {
        match kind {
            ToolKind::Read => Self::Reading,
            ToolKind::Edit => Self::Changing,
            ToolKind::Search => Self::Searching,
            ToolKind::Run => Self::Running,
            ToolKind::Fetch => Self::Browsing,
            ToolKind::Mia | ToolKind::Other => Self::Other,
        }
    }
}

impl From<&Act> for WorkKind {
    fn from(act: &Act) -> Self {
        match act {
            Act::LookedAround | Act::Read(_) | Act::ReadBoard(_) => Self::Reading,
            Act::Sent(_)
            | Act::Posted(..)
            | Act::Stopped(_)
            | Act::Settled(..)
            | Act::Proposed(..)
            | Act::Began(_)
            | Act::Ended(_) => Self::HandingOver,
            Act::Moved(_, ItemState::NeedsYou(_)) => Self::Asking,
            Act::Created(_) | Act::Moved(..) => Self::Item,
            Act::Planned(_) | Act::Unplanned(_) => Self::Automation,
            Act::Noted(_) => Self::Changing,
            Act::Page(_) => Self::Browsing,
        }
    }
}
