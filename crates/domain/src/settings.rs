use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{AgentChoice, AgentId, CustomAgent, Mode, PermissionMode, Selection};

/// How the user runs their agents, in the form it is stored in: as JSON under
/// [`AgentSettings::NAME`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// The mode of every agent for which no other is chosen.
    pub mode: Mode,
    /// The agent that new bots and sessions begin with, and that does what no one else is named
    /// for. `None` is the first one that is installed.
    pub default: Option<AgentId>,
    pub agents: BTreeMap<AgentId, AgentPreferences>,
    /// The agents that the user has added to those that mia knows.
    pub custom: Vec<CustomAgent>,
}

/// How the user runs one agent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentPreferences {
    /// Mia starts it for nothing, chooses it for nothing and offers it nowhere.
    pub blocked: bool,
    pub mode: Option<Mode>,
    /// What new bots and sessions may do.
    pub permission: PermissionMode,
    /// What applies wherever nothing else is chosen.
    pub selection: Selection,
    /// Where its program is. `None` looks it up in `PATH`.
    pub program: Option<PathBuf>,
    /// Variables it needs beside those of mia's own environment.
    pub environment: BTreeMap<String, Variable>,
}

/// The value of an environment variable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Variable {
    Text(String),
    /// It is in the system's keyring, because mia writes no secret to its own files.
    Secret,
}

impl AgentSettings {
    /// The part of the settings that holds this.
    pub const NAME: &str = "agents";

    pub fn is_blocked(&self, agent: &AgentId) -> bool {
        self.agents.get(agent).is_some_and(|it| it.blocked)
    }

    /// The [default](Self::default), unless the user has blocked it.
    pub fn usual_agent(&self) -> Option<&AgentId> {
        self.default.as_ref().filter(|it| !self.is_blocked(it))
    }

    pub fn mode(&self, agent: &AgentId) -> Mode {
        let chosen = self.agents.get(agent).and_then(|agent| agent.mode);
        chosen.unwrap_or(self.mode)
    }

    /// What a choice comes to: whatever it leaves open is as usual for the agent. The usual
    /// options are those of the usual model, so another model does without them.
    pub fn selection(&self, choice: &AgentChoice) -> Selection {
        let chosen = choice.selection.clone();
        match self.agents.get(&choice.agent).map(|it| &it.selection) {
            Some(usual) if chosen.model.is_none() || chosen.model == usual.model => {
                chosen.over(usual)
            }
            _ => chosen,
        }
    }
}

/// The browser that mia shows and lets agents use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSettings {
    /// Where its program is. `None` uses one that is installed or that mia has downloaded.
    pub program: Option<PathBuf>,
    /// The list of versions of the server from which mia downloads one, if that is not Google's.
    pub mirror: Option<String>,
}

impl BrowserSettings {
    /// The part of the settings that holds this.
    pub const NAME: &str = "browser";
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OptionValue;

    fn selection(model: Option<&str>, effort: Option<&str>) -> Selection {
        let option = |effort: &str| ("effort".into(), OptionValue::Text(effort.into()));
        Selection {
            model: model.map(Into::into),
            options: effort.map(option).into_iter().collect(),
        }
    }

    #[test]
    fn what_a_choice_leaves_open_is_as_usual_for_the_agent() {
        let agent = AgentId("one".into());
        let preferences = AgentPreferences {
            selection: selection(Some("large"), Some("high")),
            ..AgentPreferences::default()
        };
        let settings = AgentSettings {
            agents: [(agent.clone(), preferences)].into(),
            ..AgentSettings::default()
        };
        let comes_to = |agent: &AgentId, selection: Selection| {
            settings.selection(&AgentChoice {
                agent: agent.clone(),
                selection,
            })
        };
        for (chosen, expected) in [
            ((None, None), (Some("large"), Some("high"))),
            ((None, Some("low")), (Some("large"), Some("low"))),
            ((Some("large"), None), (Some("large"), Some("high"))),
            // It may not even have such an option.
            ((Some("small"), None), (Some("small"), None)),
        ] {
            let chosen = selection(chosen.0, chosen.1);
            let expected = selection(expected.0, expected.1);
            assert_eq!(comes_to(&agent, chosen), expected);
        }
        let other = AgentId("other".into());
        assert_eq!(comes_to(&other, Selection::default()), Selection::default());
    }
}
