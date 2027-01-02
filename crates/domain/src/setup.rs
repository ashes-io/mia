use serde::{Deserialize, Serialize};

use crate::{
    AgentChoice, AgentId, AgentSettings, Bot, Mode, PermissionMode, Profile, Selection,
    TemplateSettings,
};

/// The template of whoever takes on a task that names nobody.
const LEAD: &str = "tech-lead";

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

    /// How somebody new is run: with the user's default agent, or else that of the newest bot or the
    /// first one on offer, as far as the user has it. `None` if the user has blocked them all.
    ///
    /// `is_missing` is asked about one agent after the other, whether it cannot be used.
    pub fn usual(
        settings: &AgentSettings,
        newest: Option<&Bot>,
        offered: &[AgentId],
        mut is_missing: impl FnMut(&AgentId) -> bool,
    ) -> Option<Self> {
        let newest = newest.map(|bot| &bot.agent.agent);
        let newest = newest.filter(|it| !settings.is_blocked(it));
        let agent = settings.usual_agent().or_else(|| {
            let all: Vec<_> = newest.into_iter().chain(offered).collect();
            let there = all.iter().find(|it| !is_missing(it));
            there.or(all.first()).copied()
        })?;
        Some(Self::of(agent.clone(), settings))
    }

    /// How whoever takes on a task that names nobody is run: with the agent of its template if the
    /// user has that, or else as usual.
    pub fn of_lead(
        templates: &TemplateSettings,
        settings: &AgentSettings,
        newest: Option<&Bot>,
        offered: &[AgentId],
        mut is_missing: impl FnMut(&AgentId) -> bool,
    ) -> Option<Self> {
        let templates = templates.effective_enabled();
        let lead = templates.into_iter().find(|it| it.id == LEAD);
        let agent = lead.and_then(|it| it.agent);
        match agent.filter(|it| !is_missing(&it.agent)) {
            Some(agent) => Some(Self {
                agent: agent.clone(),
                ..Self::of(agent.agent, settings)
            }),
            None => Self::usual(settings, newest, offered, is_missing),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AgentPreferences;

    fn id(name: &str) -> AgentId {
        AgentId(name.into())
    }

    fn agent(setup: Option<Setup>) -> Option<String> {
        setup.map(|it| it.agent.agent.0)
    }

    #[test]
    fn somebody_new_runs_with_the_first_agent_that_is_there_unless_the_user_has_a_default() {
        let offered = [id("one"), id("two")];
        let mut settings = AgentSettings::default();
        let usual = |settings: &AgentSettings, missing: &[&str]| {
            let is_missing = |it: &AgentId| missing.contains(&&*it.0);
            agent(Setup::usual(settings, None, &offered, is_missing))
        };
        assert_eq!(usual(&settings, &[]).as_deref(), Some("one"));
        assert_eq!(usual(&settings, &["one"]).as_deref(), Some("two"));
        assert_eq!(usual(&settings, &["one", "two"]).as_deref(), Some("one"));
        // The user hears what is wrong with it.
        settings.default = Some(id("two"));
        assert_eq!(usual(&settings, &["two"]).as_deref(), Some("two"));
        let blocked = AgentPreferences {
            blocked: true,
            ..AgentPreferences::default()
        };
        settings.agents.insert(id("two"), blocked);
        assert_eq!(usual(&settings, &[]).as_deref(), Some("one"));
        assert_eq!(Setup::usual(&settings, None, &[], |_| false), None);
    }

    #[test]
    fn a_task_goes_to_the_agent_of_the_lead_if_the_user_has_it() {
        let mut templates = TemplateSettings::default();
        let choice = AgentChoice {
            agent: id("two"),
            selection: Selection::default(),
        };
        templates.set_agent(LEAD, Some(choice));
        let of_lead = |missing: &str| {
            let is_missing = |it: &AgentId| it.0 == missing;
            let settings = AgentSettings::default();
            let offered = [id("one")];
            agent(Setup::of_lead(
                &templates, &settings, None, &offered, is_missing,
            ))
        };
        assert_eq!(of_lead("").as_deref(), Some("two"));
        assert_eq!(of_lead("two").as_deref(), Some("one"));
    }
}
