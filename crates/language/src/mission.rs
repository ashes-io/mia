//! How missions and those who take part in them are called, and what one has come to.

use mia_domain::{
    CustomDuty, Duty, Ending, Formation, InCommon, Mission, MissionState, PartStanding, Party,
    Workbench,
};

use crate::{Language, joined};

impl Language {
    /// What a formation is called.
    pub fn formation(self, formation: Formation) -> &'static str {
        match formation {
            Formation::Orchestrator => self.formation_orchestrator(),
            Formation::Swarm => self.formation_swarm(),
            Formation::Teamwork => self.formation_teamwork(),
            Formation::Workflow => self.formation_workflow(),
        }
    }

    /// What somebody is there to do. `own` are the duties that the user has added.
    pub fn duty(self, duty: &Duty, own: &[CustomDuty]) -> String {
        let name = match duty {
            Duty::Lead => self.duty_lead(),
            Duty::Explore => self.duty_explore(),
            Duty::Build => self.duty_build(),
            Duty::Review => self.duty_review(),
            Duty::Challenge => self.duty_challenge(),
            Duty::Audit => self.duty_audit(),
            Duty::Custom(id) => match own.iter().find(|duty| duty.id == *id) {
                Some(duty) => return duty.name.clone(),
                None => self.duty_gone(),
            },
        };
        name.into()
    }

    /// What a mission is called: by its goal.
    pub fn mission(self, mission: &Mission, workbench: &Workbench) -> String {
        let goal = workbench.item(mission.terms.goal);
        goal.map_or_else(|| self.a_mission().into(), |goal| goal.title.clone())
    }

    /// What mia asks once a mission has left changes on its branch.
    pub fn what_becomes_of_mission(self, mission: &Mission, workbench: &Workbench) -> &'static str {
        let report = workbench.mission_report(mission);
        let all_done = mission.state() == MissionState::Over(Ending::Reached)
            && report
                .parts
                .iter()
                .all(|part| part.standing != PartStanding::StayedOpen);
        match all_done {
            true => self.mission_is_done(),
            false => self.mission_ended_early(),
        }
    }

    /// Title and body drafted from a mission's goal, brief findings, items, and judgements.
    pub fn mission_draft(self, mission: &Mission, workbench: &Workbench) -> (String, String) {
        let report = workbench.mission_report(mission);
        let own = &mission.terms.duties;
        let title = report
            .goal
            .map(|goal| goal.title.trim().to_owned())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| self.a_mission().into());
        let mut lines = Vec::new();
        for entry in &report.requirements {
            let how = match entry.finding {
                Some(finding) => finding.how.trim(),
                None => self.not_audited_yet(),
            };
            lines.push(format!("- {}: {how}", entry.requirement.text.trim()));
        }
        for part in &report.parts {
            let mut details = Vec::new();
            match part.standing {
                PartStanding::Joined => {}
                PartStanding::PutOff => details.push(self.part_put_off().to_owned()),
                PartStanding::StayedOpen => details.push(self.part_stayed_open().to_owned()),
            }
            if let Some(builder) = part
                .built_by
                .filter(|_| part.standing == PartStanding::Joined && !part.item.is_whole())
            {
                details.push(self.built_by(&self.party(Party::Worker(builder), workbench)));
            }
            for judge in &part.judged_by {
                let duty = self.duty(judge.duty, own);
                let who = self.party(Party::Worker(judge.session), workbench);
                let mut line = self.judged_by(judge.checked.trim(), &duty, &who);
                if let Some(shares) = judge.shares {
                    let note = match shares {
                        InCommon::Agent => self.same_agent(),
                        InCommon::AgentAndModel => self.same_agent_and_model(),
                    };
                    line = joined([line, note.into()]);
                }
                details.push(line);
            }
            let head = format!("#{} {}", part.item.number, part.item.title.trim());
            let line = match details.is_empty() {
                true => format!("- {head}"),
                false => format!("- {}", joined([head, details.join("; ")])),
            };
            lines.push(line);
        }
        (title, lines.join("\n"))
    }

    /// Commit message drafted from a mission's goal, brief findings, items, and judgements.
    pub fn mission_commit_message(self, mission: &Mission, workbench: &Workbench) -> String {
        let (title, body) = self.mission_draft(mission, workbench);
        match body.is_empty() {
            true => title,
            false => format!("{title}\n\n{body}"),
        }
    }
}
