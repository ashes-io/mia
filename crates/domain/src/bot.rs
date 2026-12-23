use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{AutomationId, BotId, Face, ProjectId, Schedule, Selection, SessionId};

/// A lasting teammate. Its identity and memory are files beside this record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    pub id: BotId,
    pub name: String,
    /// What it is for, in one sentence.
    pub job: String,
    /// Bots from before there were faces all have the default one.
    #[serde(default)]
    pub face: Face,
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

impl Project {
    /// `None` until the user has trusted the project.
    pub fn folder(&self) -> Option<TrustedFolder> {
        self.trusted.then(|| TrustedFolder(self.path.clone()))
    }
}

/// A folder in which an agent may start, and run whatever it finds there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedFolder(PathBuf);

impl TrustedFolder {
    /// A folder that mia made itself: for a bot, or as a worktree of a trusted project.
    pub fn made_by_mia(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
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
    /// Everything planned up to this moment has been run or given up.
    pub settled: Timestamp,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunIn {
    #[default]
    Home,
    NewSession,
}

/// One time an automation was due or started by hand. The start tells its runs apart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub automation: AutomationId,
    pub at: Timestamp,
    pub result: RunResult,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunResult {
    /// The bot was woken in this session.
    Started(SessionId),
    /// Nobody was there at the planned time, and it is too late to make up for it.
    Missed,
    /// The precheck did not succeed.
    Skipped,
    Failed {
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    #[test]
    fn only_a_trusted_project_has_a_folder_to_work_in() {
        let mut project = Project {
            id: Uuid::from_u128(1).into(),
            name: "Decoder".into(),
            path: "/work/decoder".into(),
            trusted: false,
        };
        assert_eq!(project.folder(), None);
        project.trusted = true;
        assert_eq!(project.folder().unwrap().path(), "/work/decoder");
    }
}
