use serde::{Deserialize, Serialize};

use crate::{Decision, Dialog, ToolCall};

/// Something an agent asks the user and cannot go on without.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inquiry {
    pub id: InquiryId,
    pub subject: Subject,
}

/// The agent's name for an inquiry.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InquiryId(pub String);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Subject {
    /// May it use this tool?
    Tool {
        call: ToolCall,
        /// Why it asks, in the agent's words.
        reason: Option<String>,
        /// The answers it takes.
        approvals: Vec<Approval>,
    },
    /// What does the user want? Questions asked together are answered together.
    Decisions(Vec<Decision>),
    /// Something that the agent's own interface asks, and that can only be answered there.
    Elsewhere {
        dialog: Dialog,
        /// What it is about, in the agent's words.
        words: Option<String>,
    },
}

impl Subject {
    pub fn dialog(&self) -> Dialog {
        match self {
            Self::Tool { .. } => Dialog::Approval,
            Self::Decisions(_) => Dialog::Question,
            Self::Elsewhere { dialog, .. } => *dialog,
        }
    }
}

/// One way to answer an agent that asks to use a tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub id: String,
    pub effect: Effect,
    /// What the answer covers, in the agent's words, where `effect` does not say it all.
    pub scope: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    AllowOnce,
    /// Later calls of the same sort are not asked about until the agent's program ends.
    AllowForSession,
    Deny,
}

/// The user's answer to an [`Inquiry`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Response {
    /// The id of the approval chosen.
    Approval(String),
    /// What was picked or written, for each question in turn.
    Answers(Vec<Vec<String>>),
}
