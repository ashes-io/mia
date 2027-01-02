//! How missions and those who take part in them are called, and what one has come to.

use jiff::Timestamp;
use mia_domain::{
    CustomDuty, Duty, Ending, Everybody, Formation, InCommon, Leads, Mission, MissionLimits,
    MissionState, PartStanding, Party, SessionState, Sign, Workbench,
};

use crate::{Language, joined};

/// How a mission stands, in a sign and a few words.
pub struct MissionStands {
    pub sign: Sign,
    pub words: String,
}

impl MissionStands {
    /// How `mission` stands now. What needs the user comes first.
    pub fn of(mission: &Mission, workbench: &Workbench, l: Language) -> Self {
        let awaits_landing = mission
            .landing
            .and_then(|id| workbench.session(id))
            .is_some_and(mia_domain::Session::is_undecided);
        let (sign, words) = match mission.state() {
            _ if mission.standstill().is_some() => (Sign::NeedsYou, l.needs_you_now()),
            _ if awaits_landing => (Sign::NeedsYou, l.changes_wait_for_you()),
            MissionState::AtWork => return Self::at_work(mission, workbench, l),
            MissionState::Stopped(_) => (Sign::Stopped, l.mission_is_paused()),
            MissionState::Over(Ending::Reached) => (Sign::Done, l.goal_is_reached()),
            MissionState::Over(Ending::GivenUp) => (Sign::Failed, l.goal_is_given_up()),
            MissionState::Over(Ending::Canceled) => (Sign::Stopped, l.mission_is_canceled()),
        };
        let words = words.into();
        Self { sign, words }
    }

    fn at_work(mission: &Mission, workbench: &Workbench, l: Language) -> Self {
        let everybody = Everybody::of(mission, workbench);
        // Whoever tries again by itself needs nobody.
        let is_stuck = |state: &SessionState| state.needs_user(Timestamp::MIN);
        let (sign, words) = match everybody.running().count() {
            // Of all that goes on, this matters most to the user.
            _ if everybody.present().any(|one| is_stuck(&one.session.state)) => {
                (Sign::NeedsYou, l.needs_you_now().into())
            }
            0 => (Sign::Waiting, l.nobody_works_now().into()),
            count => (Sign::AtWork, l.so_many_work(count)),
        };
        Self { sign, words }
    }
}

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

    /// How it goes about a goal if `bot` begins the mission.
    pub fn how_they_work(self, formation: Formation, bot: &str) -> String {
        match formation {
            Formation::Orchestrator => self.how_an_orchestrator_works(bot),
            Formation::Swarm => self.how_a_swarm_works().into(),
            Formation::Teamwork => self.how_teamwork_goes().into(),
            Formation::Workflow => self.how_a_workflow_goes().into(),
        }
    }

    /// How it goes about a goal if `bot` begins the mission, and what it is good for.
    pub fn about_formation(self, formation: Formation, bot: &str) -> (String, &'static str) {
        let what_for = match formation {
            Formation::Orchestrator => self.what_an_orchestrator_is_for(),
            Formation::Swarm => self.what_a_swarm_is_for(),
            Formation::Teamwork => self.what_teamwork_is_for(),
            Formation::Workflow => self.what_a_workflow_is_for(),
        };
        (self.how_they_work(formation, bot), what_for)
    }

    /// What a way to work on a task is called, and what it does. `None` leaves it to the bot.
    pub fn work_mode(self, formation: Option<Formation>) -> (&'static str, String) {
        match formation {
            None => (
                self.work_mode_auto(),
                self.what_work_mode_auto_does().into(),
            ),
            Some(it @ Formation::Orchestrator) => {
                (self.formation(it), self.how_an_orchestrator_runs().into())
            }
            Some(it) => (self.formation(it), self.about_formation(it, "").1.into()),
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

    /// How long a mission goes on, or went on before it stopped.
    pub fn time_of_mission(self, mission: &Mission, now: Timestamp) -> String {
        let until = match mission.is_at_work() {
            true => now,
            false => mission.since(),
        };
        self.elapsed(until.duration_since(mission.used().since))
    }

    /// Who leads or looks after it, how it is arranged, and in which project it is.
    pub fn about_mission(self, mission: &Mission, workbench: &Workbench) -> String {
        let formation = mission.terms.formation;
        let bot = workbench.bot(mission.space.bot).map(|bot| self.bot(bot));
        let bot = bot.map(|bot| match formation.arrangement().lead {
            Leads::Bot => self.led_by(&bot),
            Leads::Member | Leads::Script => self.looked_after_by(&bot),
        });
        let project = workbench.project_name(mission.space.project);
        joined(
            [bot, Some(self.formation(formation).into()), project]
                .into_iter()
                .flatten(),
        )
    }

    /// How far a mission may go, in a few words for each limit.
    pub fn mission_limits(self, limits: &MissionLimits) -> Vec<String> {
        let members = limits.members.map(|m| self.so_many_at_once(m));
        let tokens = limits.tokens.map(|tokens| self.tokens(tokens));
        let time = limits.time.map(|time| match time.as_hours() {
            hours if hours > 0 && hours % 24 == 0 => self.days(hours / 24),
            hours => self.hours(hours),
        });
        let shown: Vec<_> = [members, tokens, time].into_iter().flatten().collect();
        if shown.is_empty() {
            vec![self.unlimited().into()]
        } else {
            shown
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;
    use mia_domain::MissionLimits;

    use crate::Language;

    #[test]
    fn a_limit_of_whole_days_is_told_in_days() {
        for (hours, expected) in [(8, "8 h"), (36, "36 h"), (168, "7 d")] {
            let limits = MissionLimits {
                time: Some(SignedDuration::from_hours(hours)),
                ..MissionLimits::unlimited()
            };
            assert_eq!(Language::EN.mission_limits(&limits), [expected]);
        }
    }
}
