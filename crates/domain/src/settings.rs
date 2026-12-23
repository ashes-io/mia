use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{AgentChoice, AgentId, Mode};

/// How the user runs their agents, in the form it is stored in: as JSON under
/// [`AgentSettings::NAME`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// The mode of every agent for which no other is chosen.
    pub mode: Mode,
    /// What new bots and sessions begin with, and who does what no one else is named for.
    /// `None` is the first agent that is installed.
    pub default: Option<AgentChoice>,
    pub agents: BTreeMap<AgentId, AgentPreferences>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentPreferences {
    pub mode: Option<Mode>,
    /// Where its program is. `None` looks it up in `PATH`.
    pub program: Option<PathBuf>,
    /// Variables it needs beside those of mia's own environment. They are stored as they are,
    /// so a secret does not belong here.
    pub environment: BTreeMap<String, String>,
}

impl AgentSettings {
    /// The part of the settings that holds this.
    pub const NAME: &str = "agents";

    pub fn mode(&self, agent: &AgentId) -> Mode {
        let chosen = self.agents.get(agent).and_then(|agent| agent.mode);
        chosen.unwrap_or(self.mode)
    }
}
