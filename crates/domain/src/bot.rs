use std::path::PathBuf;

use jiff::SignedDuration;
use serde::{Deserialize, Serialize};

use crate::{AutomationId, BotId, ProjectId, Schedule, Selection};

/// A lasting teammate. Its identity and memory are files beside this record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    pub id: BotId,
    pub name: String,
    /// What it is for, in one sentence.
    pub job: String,
    pub agent: AgentChoice,
    /// `None` follows the mode chosen for the agent.
    pub mode: Option<Mode>,
    pub permission: PermissionMode,
    /// Nothing runs for a paused bot.
    pub paused: bool,
}

/// Names an agent, whether mia ships its adapter or the user added it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentId(pub String);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentChoice {
    pub agent: AgentId,
    #[serde(default)]
    pub selection: Selection,
}

/// How a session is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// mia's own view of the conversation.
    #[default]
    Chat,
    /// The agent's own interface.
    Terminal,
}

/// What an agent may do without asking the user.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionMode {
    #[default]
    Ask,
    AcceptEdits,
    FullAccess,
}

/// A folder the user has added. No agent starts in one that is not trusted,
/// because agents run hooks and servers that a repository brings along.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub path: PathBuf,
    pub trusted: bool,
}

/// A rule that wakes a bot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: AutomationId,
    pub name: String,
    pub bot: BotId,
    pub schedule: Schedule,
    pub instructions: String,
    pub run_in: RunIn,
    /// A shell command that has to succeed before a scheduled run starts.
    pub precheck: Option<String>,
    /// A run missed while mia was not running is made up for within this time.
    pub grace: SignedDuration,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunIn {
    #[default]
    Home,
    NewSession,
}
