use serde::{Deserialize, Serialize};

use crate::{BotId, ProjectId};

/// What a bot has in one project: its Home, its memory there, its items, workers and automations.
/// Nothing in one space is seen from another, and a bot can be at work in all of them at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Space {
    pub bot: BotId,
    /// `None` is the space for everything that belongs to no project. Every bot has it.
    pub project: Option<ProjectId>,
}

impl Space {
    pub fn without_project(bot: BotId) -> Self {
        Self { bot, project: None }
    }

    pub fn in_project(bot: BotId, project: ProjectId) -> Self {
        let project = Some(project);
        Self { bot, project }
    }

    /// The space of another bot in the same project.
    pub fn of(self, bot: BotId) -> Self {
        Self { bot, ..self }
    }
}

/// How much there is in some spaces that goes with them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub sessions: usize,
    pub open_items: usize,
    pub automations: usize,
    pub missions: usize,
}
