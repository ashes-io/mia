use serde::{Deserialize, Serialize};

use crate::{Need, SessionState};

/// What the desktop calls the user for while they are not looking at mia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoticeSettings {
    /// Somebody asks them something and waits.
    pub questions: bool,
    /// The changes of a worker are ready to be looked at.
    pub changes: bool,
    /// Something has failed or was cut off, and does not go on by itself.
    pub trouble: bool,
}

impl Default for NoticeSettings {
    fn default() -> Self {
        Self {
            questions: true,
            changes: true,
            trouble: true,
        }
    }
}

impl NoticeSettings {
    /// The part of the settings that holds this.
    pub const NAME: &str = "notices";

    pub fn call_for(&self, need: &Need) -> bool {
        match need {
            Need::Decision { .. }
            | Need::Page { .. }
            | Need::Chain { .. }
            | Need::Mission { .. }
            | Need::Proposal(_) => self.questions,
            Need::Session(session) if matches!(session.state, SessionState::Asking(_)) => {
                self.questions
            }
            Need::Changes { .. } => self.changes,
            Need::Session(_)
            | Need::Automation { .. }
            | Need::Unconfirmed { .. }
            | Need::CutOff(_) => self.trouble,
        }
    }
}
