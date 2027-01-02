use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{BotId, Leftover, Portrait, ProjectId, Selection};

/// A lasting teammate. Its identity and memory are files beside this record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bot {
    pub id: BotId,
    pub name: String,
    /// What it is, in a word or two, such as engineer. Empty if it has none.
    #[serde(default)]
    pub position: String,
    /// What it is for, in one sentence.
    pub job: String,
    pub portrait: Portrait,
    pub agent: AgentChoice,
    /// `None` follows the mode chosen for the agent.
    pub mode: Option<Mode>,
    pub permission: PermissionMode,
    /// Nothing runs for a paused bot.
    pub paused: bool,
    /// The projects in whose spaces nothing runs either. `None` is the space without one.
    #[serde(default)]
    pub paused_in: BTreeSet<Option<ProjectId>>,
    /// Whether it and its workers can use the browser.
    #[serde(default = "yes")]
    pub browser: bool,
    /// Template identifier from which this bot was generated, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

fn yes() -> bool {
    true
}

/// One of the Markdown files that belong to a bot, as seen from one of its spaces. The user and the
/// bot may both change them at any time.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BotFile {
    /// The same in all spaces.
    Identity,
    /// What the bot has noted in this space.
    Memory,
    /// What the bot has noted for active short-term work in this space.
    ShortTermMemory,
    /// What it has noted there about one larger subject, by its name.
    Topic(String),
    /// Shared across every bot and session in this space's project.
    ProjectMemory,
    /// Short-term shared working notes for this space's project.
    ProjectShortTermMemory,
    /// Shared across every bot and session in this space's project, for one larger subject.
    ProjectTopic(String),
}

/// What one of these files holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub text: String,
    /// When it was last changed, by whomever. `None` if the disk does not say so.
    pub changed_at: Option<Timestamp>,
}

/// Names an agent, whether mia ships its adapter or the user added it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentId(pub String);

/// An agent that the user has added by naming its command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomAgent {
    pub id: AgentId,
    pub name: String,
    /// The name of its program, or the path to it.
    pub program: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    /// The only mode it has. For Chat the command has to speak the Agent Client Protocol. For
    /// Terminal it can be any that shows something on a terminal.
    pub mode: Mode,
}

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

impl Mode {
    pub fn other(self) -> Self {
        match self {
            Self::Chat => Self::Terminal,
            Self::Terminal => Self::Chat,
        }
    }
}

/// What an agent may do without asking the user, from the least to the most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PermissionMode {
    #[default]
    Ask,
    AcceptEdits,
    FullAccess,
}

impl PermissionMode {
    /// What whoever works for a mission can be allowed at once. They change files in copies of
    /// their own, so they never ask about that.
    pub const FOR_MEMBERS: [Self; 2] = [Self::AcceptEdits, Self::FullAccess];

    /// What a worker may do: as much as whoever starts it, and as its bot. It changes files without
    /// asking in any case: they are in a copy of its own, and what it did there is looked at before
    /// it lands.
    pub fn of_worker(host: Self, bot: Self) -> Self {
        Self::AcceptEdits.max(host).max(bot)
    }
}

/// A folder the user has added. No agent starts in one that is not trusted,
/// because agents run hooks and servers that a repository brings along.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub path: PathBuf,
    pub trusted: bool,
    /// Pages of its sessions open in the browser's lasting profile, where logins stay. All such
    /// projects share it.
    #[serde(default)]
    pub lasting_logins: bool,
    /// What deleted workers have left, as far as mia may look. It is looked up at every start.
    #[serde(default)]
    pub leftovers: Vec<Arc<Leftover>>,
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
            lasting_logins: false,
            leftovers: Vec::new(),
        };
        assert_eq!(project.folder(), None);
        project.trusted = true;
        assert_eq!(project.folder().unwrap().path(), "/work/decoder");
    }
}
