use mia_domain::Formation;

use crate::Language;

impl Language {
    pub fn formation(self, formation: Formation) -> &'static str {
        match formation {
            Formation::Orchestrator => self.formation_orchestrator(),
            Formation::Swarm => self.formation_swarm(),
            Formation::Teamwork => self.formation_teamwork(),
            Formation::Workflow => self.formation_workflow(),
        }
    }

    /// How it goes about a goal if `bot` begins the mission.
    pub fn how_they_work(self, formation: Formation, bot: &str) -> String {
        match formation {
            Formation::Orchestrator => self.how_an_orchestrator_works(bot),
            Formation::Swarm => self.how_a_swarm_works().into(),
            Formation::Teamwork => self.how_teamwork_goes().into(),
            Formation::Workflow => self.how_a_workflow_goes().into(),
        }
    }
}
