use std::{fmt, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{AgentId, Mode, PermissionMode};

/// What there is to know about an agent before it runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: AgentId,
    pub name: String,
    pub tile: AgentTile,
    /// The name of its program.
    pub program: String,
    /// The oldest version that works. `None` if mia knows nothing about the program, and then it
    /// is not even asked for its version.
    pub needs: Option<Version>,
    /// The web page that tells how to install it.
    pub guide: Option<String>,
    pub chat: Option<Capabilities>,
    pub terminal: Option<Capabilities>,
}

impl Profile {
    /// `None` if the agent does not have the mode.
    pub fn capabilities(&self, mode: Mode) -> Option<&Capabilities> {
        match mode {
            Mode::Chat => self.chat.as_ref(),
            Mode::Terminal => self.terminal.as_ref(),
        }
    }

    /// The mode in which a session is shown. Without a wish it is the `usual` one, or else one
    /// that the agent has. `None` if the agent does not have what is wanted.
    pub fn mode(&self, wanted: Option<Mode>, usual: Mode) -> Option<Mode> {
        let candidates = match wanted {
            Some(mode) => vec![mode],
            None => vec![usual, Mode::Chat, Mode::Terminal],
        };
        let has = |mode: &Mode| self.capabilities(*mode).is_some();
        candidates.into_iter().find(has)
    }
}

/// The small tile by which the user knows an agent wherever there is no room for its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTile {
    pub letter: char,
    pub color: TileColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TileColor {
    Orange,
    Graphite,
    Violet,
    Sky,
    Teal,
}

/// What an agent can do in one mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Those to choose from. Empty if only the agent itself decides what it may do.
    pub permissions: Vec<PermissionMode>,
    /// Input reaches the agent without disturbing what the user has typed but not sent.
    pub keeps_drafts: bool,
    /// New settings count without starting the agent again.
    pub takes_settings: bool,
    /// The agent says how many tokens it used.
    pub reports_usage: bool,
    /// mia gives it its tools. Otherwise only the user could.
    pub has_tools: bool,
    /// Its model sees the pictures that come with the user's words. Otherwise the words say where
    /// their files are.
    pub takes_pictures: bool,
    /// The `@` by which the user names a file stays before its path. Otherwise only the path
    /// stands among the words.
    pub marks_files: bool,
    /// A command that the user has written for the shell is run, where the agent works.
    pub runs_commands: bool,
}

/// Where the user has an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installation {
    pub program: PathBuf,
    /// `None` if mia did not ask for it.
    pub version: Option<Version>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Version(pub u32, pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.0, self.1, self.2)
    }
}
