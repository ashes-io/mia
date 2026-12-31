use std::collections::HashSet;

use gpui_kit::*;
use jiff::Timestamp;
use mia_domain::{
    AgentChoice, AgentId, AgentNow, AgentSettings, Bot, BotId, Mission, ModelSpec, Profile,
    Selection, Staff, TemplateSettings, Who, Workbench,
};

use crate::{bot::template_settings_in, window::desk::Desk};

/// Everybody who could do a duty, as far as the window has found out.
pub struct People {
    pub bots: Vec<Bot>,
    pub profiles: Vec<Profile>,
    pub now: Timestamp,
    agents: Vec<AgentNow>,
    settings: AgentSettings,
    templates: TemplateSettings,
}

impl People {
    /// Only the agents of those who are `named` (or configured on a template) are asked for their
    /// models, because every such question starts a program. The answers are there when the agents
    /// of the desk say so.
    pub fn of<'a>(
        desk: &Entity<Desk>,
        named: impl IntoIterator<Item = &'a Who>,
        cx: &mut App,
    ) -> Self {
        let desk = desk.read(cx);
        let (workbench, settings) = (desk.workbench().clone(), desk.agent_settings());
        let templates = template_settings_in(&workbench);
        let named: HashSet<AgentId> = named
            .into_iter()
            .filter_map(|who| match who {
                Who::AsTheBot => None,
                Who::Agent(choice) => Some(&choice.agent),
                Who::Bot(id) => workbench.bot(*id).map(|bot| &bot.agent.agent),
            })
            .chain(templates.configured_agents())
            .cloned()
            .collect();
        let now = desk.now();
        desk.agents().clone().update(cx, |known, cx| {
            let profiles = known.profiles().to_vec();
            let agents = profiles.iter().map(|profile| {
                let found = known.installation(&profile.id, cx).cloned();
                let is_asked = matches!(found, Some(Ok(_))) && named.contains(&profile.id);
                let models = is_asked.then(|| known.models(&profile.id, cx).cloned());
                let models = models.flatten().and_then(Result::ok);
                let limited_until = workbench.limited_until(&profile.id, now);
                AgentNow::new(profile, found.as_ref(), models, limited_until)
            });
            Self {
                agents: agents.collect(),
                bots: workbench.bots.clone(),
                profiles,
                now,
                settings,
                templates,
            }
        })
    }

    /// As things stand in a mission, where an agent may keep failing somebody.
    pub fn in_mission(mut self, mission: &Mission, workbench: &Workbench) -> Self {
        for agent in &mut self.agents {
            agent.keeps_failing = workbench.keeps_failing(&agent.id, mission);
        }
        self
    }

    pub fn staff(&self) -> Staff<'_> {
        Staff {
            bots: &self.bots,
            agents: &self.agents,
            settings: &self.settings,
            templates: &self.templates,
        }
    }

    pub fn bot(&self, id: BotId) -> Option<&Bot> {
        self.bots.iter().find(|bot| bot.id == id)
    }

    pub fn profile(&self, id: &AgentId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == *id)
    }

    /// The model with which an agent runs, if it is known, and what is chosen for it.
    pub fn runs(&self, choice: &AgentChoice) -> (Option<&ModelSpec>, Selection) {
        let selection = self.settings.selection(choice);
        let agent = self.agents.iter().find(|agent| agent.id == choice.agent);
        let mut models = agent
            .into_iter()
            .flat_map(|agent| agent.models.iter().flatten());
        let model = match &selection.model {
            Some(id) => models.find(|model| model.id == *id),
            None => models.next(),
        };
        (model, selection)
    }
}
