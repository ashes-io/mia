use serde::{Deserialize, Serialize};

use crate::{AgentChoice, AgentId, AgentSettings, Bot, Mode, PermissionMode, Profile, Selection};

/// How an agent is run, for a bot or in a session of the user's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub agent: AgentChoice,
    /// `None` follows the mode chosen for the agent.
    pub mode: Option<Mode>,
    pub permission: PermissionMode,
}

impl Setup {
    /// What somebody new begins with. Nothing is chosen, so that the usual applies.
    pub fn of(agent: AgentId, settings: &AgentSettings) -> Self {
        let preferences = settings.agents.get(&agent);
        Self {
            permission: preferences.map(|it| it.permission).unwrap_or_default(),
            agent: AgentChoice {
                agent,
                selection: Selection::default(),
            },
            mode: None,
        }
    }

    pub fn apply(self, bot: &mut Bot) {
        bot.agent = self.agent;
        bot.mode = self.mode;
        bot.permission = self.permission;
    }

    /// The same with another agent, as far as that one can do it. What was as usual before is as
    /// usual for that one.
    pub fn with_agent(&self, profile: &Profile, settings: &AgentSettings) -> Self {
        let has = |mode: &Mode| profile.capabilities(*mode).is_some();
        let before = Self::of(self.agent.agent.clone(), settings);
        let mut setup = Self::of(profile.id.clone(), settings);
        setup.mode = self.mode.filter(has);
        if self.permission != before.permission {
            setup.permission = self.permission;
        }
        setup.fitted(profile, settings.mode(&profile.id))
    }

    pub fn with_mode(&self, mode: Option<Mode>, profile: &Profile, usual: Mode) -> Self {
        let setup = Self {
            mode,
            ..self.clone()
        };
        setup.fitted(profile, usual)
    }

    /// What the agent can be allowed to do in this mode. Nothing, if it decides that by itself.
    pub fn permissions<'a>(&self, profile: &'a Profile, usual: Mode) -> &'a [PermissionMode] {
        let mode = profile.mode(self.mode, usual);
        let capabilities = mode.and_then(|mode| profile.capabilities(mode));
        capabilities.map_or(&[], |it| &it.permissions)
    }

    /// Falls back on a permission mode that the agent has.
    fn fitted(self, profile: &Profile, usual: Mode) -> Self {
        let known = self.permissions(profile, usual);
        let permission = match known.first() {
            Some(first) if !known.contains(&self.permission) => *first,
            _ => self.permission,
        };
        Self { permission, ..self }
    }
}

impl From<&Bot> for Setup {
    fn from(bot: &Bot) -> Self {
        Self {
            agent: bot.agent.clone(),
            mode: bot.mode,
            permission: bot.permission,
        }
    }
}
