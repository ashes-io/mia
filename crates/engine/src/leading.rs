//! Missions that a member leads, from one milestone to the next. The bot stays with the user. mia
//! keeps everything that is known in such a mission, so that a fresh member can take the lead at
//! any time, and nobody who has worked on the goal says that it is reached.

use mia_domain::{
    Act, Context, Course, Duty, Ending, Gate, Item, Kind, Leads, Message, Mission, MissionId, Part,
    Party, Round, Scope, Session, SessionId, Stage, Verdict,
};

use crate::{
    core::{Core, new_id},
    judging::quote,
    missions::{ClosedMission, Place},
    proposals::describe_brief,
    staff::{Handoff, JobSender, Preference, SlotKey},
    tools::{Told, in_words},
};

/// What a mission that a member leads needs next to go on.
#[derive(PartialEq, Eq)]
enum Next {
    /// Somebody who leads it.
    Lead,
    /// It has passed everything.
    End,
    /// It was sent back too often, so the user has to say whether it goes on.
    User,
}

impl Core {
    /// Sees to it that every mission that a member leads has somebody who does, as long as there
    /// is something to lead.
    pub fn see_to_leads(&mut self) {
        let missions = self.ledger.workbench().missions.iter();
        let missions = missions.filter(|mission| mission.is_at_work());
        let next = missions.filter_map(|mission| Some((mission.id, self.next_for(mission)?)));
        for (mission, next) in next.collect::<Vec<_>>() {
            match next {
                Next::Lead => self.appoint_lead(mission),
                Next::End => self.reach_goal(mission),
                Next::User => {
                    let now = self.now();
                    let mission = self.ledger.edit::<Mission>(mission);
                    mission.into_iter().for_each(|it| it.fail_to_pass(now));
                }
            }
        }
    }

    fn next_for(&self, mission: &Mission) -> Option<Next> {
        if mission.terms.formation.arrangement().lead != Leads::Member {
            return None;
        }
        let workbench = self.ledger.workbench();
        let stage = |item: &Item| item.part.as_ref().map(|part| part.gate.stage());
        let stage = match workbench.course(mission)? {
            Course::Plan => Stage::Open,
            Course::Milestone(milestone) => stage(milestone)?,
            Course::Goal => stage(workbench.item(mission.terms.goal)?)?,
        };
        let lead = mission.lead().map(|lead| lead.session);
        let is_led = lead.and_then(|lead| workbench.session(lead));
        match stage {
            Stage::Open | Stage::SentBack if is_led.is_some_and(Session::has_open_job) => None,
            Stage::Open | Stage::SentBack => Some(Next::Lead),
            Stage::Undecided => Some(Next::User),
            Stage::Passed if workbench.course(mission) == Some(Course::Goal) => {
                (!self.worktrees.is_closing(mission.id) && self.may_join(mission))
                    .then_some(Next::End)
            }
            Stage::HandedIn | Stage::Judging | Stage::Passed => None,
        }
    }

    /// Gives the lead of a mission to a fresh member, which learns from mia how things stand.
    fn appoint_lead(&mut self, id: MissionId) {
        if self.staffing.is_reserved(&SlotKey::Lead(id)) {
            return;
        }
        let now = self.now();
        let workbench = self.ledger.workbench();
        let Some(mission) = workbench.mission(id) else {
            return;
        };
        let before = mission.lead().map(|lead| lead.session);
        let old = before.and_then(|lead| workbench.session(lead));
        let is_lost =
            before.is_some() && !old.is_some_and(|old| old.verdict == Some(Verdict::Succeeded));
        if is_lost {
            let mission = self.ledger.edit::<Mission>(id);
            if !mission.is_some_and(|mission| mission.lose_lead(now)) {
                self.stirred = true;
                return;
            }
        }
        let name = Duty::Lead.name(&[]).to_owned();
        let place = Place {
            mission: id,
            duty: Duty::Lead,
            name: name.clone(),
            item: None,
            after: None,
            template: None,
            task_hint: name.clone(),
        };
        self.appoint_slot(
            SlotKey::Lead(id),
            &place,
            Preference::First,
            move |core, found| {
                let Some(mission) = core.ledger.workbench().mission(id) else {
                    return;
                };
                if !mission.is_at_work() || core.next_for(mission) != Some(Next::Lead) {
                    return;
                }
                let before = mission.lead().map(|lead| lead.session);
                let job = core.leading_job(mission);
                let enrolled = found
                    .and_then(|found| {
                        core.draft_member(
                            crate::staff::MemberSpec {
                                mission: id,
                                name: &name,
                                duty: Duty::Lead,
                                item: None,
                                takes_over: None,
                                template: None,
                                task_hint: &job,
                            },
                            found,
                        )
                    })
                    .and_then(|drafted| {
                        let handoff = before.map(Handoff::RedirectMailFrom);
                        core.enroll_member(id, drafted, JobSender::Mia(None), job, None, handoff)
                    });
                if enrolled.is_err() {
                    let now = core.now();
                    if let Some(mission) = core.ledger.edit::<Mission>(id) {
                        mission.lack_lead(now);
                        core.stirred = true;
                    }
                }
            },
        );
    }

    /// What somebody has not read yet is for somebody else.
    pub fn redirect_mail(&mut self, from: Party, to: Party) {
        let messages = self.ledger.workbench().messages.iter();
        let unread = messages.filter(|it| it.to == from && it.delivery.is_open());
        for message in unread.map(|message| message.id).collect::<Vec<_>>() {
            if let Some(message) = self.ledger.edit::<Message>(message) {
                message.to = to;
            }
        }
    }

    /// Whoever leads adds a part of the goal that is judged as a whole.
    pub fn add_milestone(&mut self, lead: SessionId, title: String, done_means: String) -> Told {
        let mission = self.led_mission(lead)?;
        let duties = mission.terms.formation.arrangement().milestone_gate;
        if duties.is_empty() {
            return Err("Nothing was created: this mission goes without milestones.".into());
        }
        let owner_session = self
            .ledger
            .workbench()
            .mission_owner_session(mission)
            .map(|session| session.id);
        let last = self.ledger.workbench().milestones_of(mission).last();
        let after = last.map(|milestone| milestone.id).into_iter().collect();
        let gate = Gate::new(duties.iter().cloned());
        let part = Part::whole(mission.id, Scope::Milestone, after, gate);
        Ok(self.add_to_mission(
            new_id(),
            mission.space,
            owner_session,
            title,
            done_means,
            part,
        ))
    }

    /// Whoever leads says that a milestone, or the whole, is as it should be. Others judge that.
    pub fn report_milestone(&mut self, lead: SessionId, text: String) -> Told {
        let mission = self.led_mission(lead)?;
        let (id, goal) = (mission.id, mission.terms.goal);
        let workbench = self.ledger.workbench();
        let work = workbench.parts_of(id);
        let open = work.filter(|it| !it.is_closed() && it.scope() != Some(Scope::Milestone));
        let open: Vec<_> = open.map(|item| format!("#{}", item.number)).collect();
        if !open.is_empty() {
            return Err(format!(
                "Nothing was sent, because this is still open: {}. Finish it or cancel it first.",
                open.join(", ")
            ));
        }
        let item = match workbench.course(mission) {
            Some(Course::Milestone(milestone)) => milestone.id,
            Some(Course::Plan) if workbench.has_passed_a_milestone(mission) => goal,
            _ => {
                return Err(
                    "Nothing was sent, because the goal has no milestone yet. Divide it with \
                     `add_milestone`, and see to the first one."
                        .into(),
                );
            }
        };
        let told = self.hand_in(lead, item, text.clone())?;
        if let Some(mission) = self.ledger.edit::<Mission>(id) {
            mission.change_lead(text);
        }
        Ok(told)
    }

    /// Whether a member that leads has hardly any room left to remember more.
    pub fn should_hand_over(&self, lead: &Session) -> bool {
        let live = self.lives.get(&lead.id);
        let context = live.and_then(|live| live.context.as_ref());
        context.is_some_and(Context::is_nearly_full)
            && lead.has_open_job()
            && lead.is_worker()
            && self.ledger.workbench().mission_led_from(lead).is_some()
    }

    /// Whoever leads gives that up for a fresh member.
    pub fn hand_over_lead(&mut self, lead: SessionId, text: String) -> Told {
        let mission = self.led_mission(lead)?.id;
        let bot = self.known(lead).ok();
        let bot = bot.and_then(|session| self.ledger.workbench().superior(session));
        let bot = bot.ok_or("Nobody has given you a job.")?;
        let posted = self
            .post(lead, bot, Kind::Note, text.clone(), None)
            .map_err(|refusal| format!("Nothing was handed over: {refusal}."))?;
        if let Some(mission) = self.ledger.edit::<Mission>(mission) {
            mission.change_lead(text);
        }
        self.close_job(lead, Verdict::Succeeded);
        self.see_to_leads();
        let told = "A fresh member leads the mission from here on, with what you have written and \
                    with all that is in Mia. Your job is over. End your turn now.";
        Ok((Act::Sent(posted.id), told.into()))
    }

    /// A milestone has passed. After the last one, others judge whether the goal is reached.
    pub fn milestone_has_passed(&mut self, mission: MissionId) {
        let now = self.now();
        let workbench = self.ledger.workbench();
        let Some(mission) = workbench.mission(mission) else {
            return;
        };
        let (goal, report) = (mission.terms.goal, mission.left_behind.clone());
        let is_last = workbench.course(mission) == Some(Course::Plan);
        if let Some(lead) = mission.lead().map(|lead| lead.session).filter(|_| is_last)
            && let Some(gate) = self.gate(goal)
        {
            gate.hand_in(lead, report, now);
            self.stirred = true;
        }
    }

    /// Nobody has found anything that the brief asks for and that is missing. The mission is over,
    /// and the bot tells the user.
    fn reach_goal(&mut self, id: MissionId) {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission(id);
        let Some((mission, lead)) = mission.and_then(|it| Some((it, it.lead()?.session))) else {
            return;
        };
        let goal = mission.terms.goal;
        let findings = self.describe_findings(mission);
        self.close_mission(id, Ending::Reached, move |core, ended| {
            let under = match ended {
                Ok(ClosedMission::Merged { commit, target }) => {
                    let branch = target.as_deref().unwrap_or("the target branch");
                    format!("All that was joined is merged into `{branch}` as {commit}.")
                }
                Ok(ClosedMission::Unmerged {
                    name,
                    hurdle: Some(hurdle),
                }) => format!(
                    "Mia could not merge the branch automatically ({hurdle}), so all that was \
                     joined waits for the user under `{name}`."
                ),
                Ok(ClosedMission::Unmerged { name, hurdle: None }) => format!(
                    "All that was joined waits for the user as one change, under the name `{name}`."
                ),
                Ok(ClosedMission::NoChanges) => "There is nothing on its branch.".into(),
                Err(hurdle) => return core.wait_for_user(lead, hurdle),
            };
            let text = format!(
                "The mission is over, and its goal is reached. Somebody who has not worked on it \
                 has held all of it against what the user has agreed to:\n\n{findings}\n\n{under} \
                 Tell them in a few sentences what has come of the mission."
            );
            core.tell_lead(lead, Kind::Joined, text, Some(goal));
        });
    }

    /// What the last judgement on the whole says about each requirement.
    fn describe_findings(&self, mission: &Mission) -> String {
        let goal = self.ledger.workbench().item(mission.terms.goal);
        let round = goal.and_then(|goal| goal.part.as_ref()?.gate.rounds().last());
        let judges = round.into_iter().flat_map(Round::judges);
        let findings = judges.filter_map(|judge| judge.said.as_ref());
        let findings = findings.flat_map(|said| &said.requirements);
        let requirements = mission.terms.brief.iter().flat_map(|it| &it.requirements);
        let lines = requirements.zip(findings).map(|(requirement, finding)| {
            let is_met = if finding.is_met { "met" } else { "not met" };
            let (text, how) = (requirement.text.trim(), finding.how.trim());
            format!("- {is_met}: {text} ({how})")
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// All that a member has to know to lead a mission from here on.
    fn leading_job(&self, mission: &Mission) -> String {
        let workbench = self.ledger.workbench();
        let brief = mission.terms.brief.as_ref();
        let mut job = brief.map_or(String::new(), describe_brief);
        let milestones = workbench.milestones_of(mission).map(|milestone| {
            let (number, title) = (milestone.number, milestone.title.trim());
            let (state, means) = (in_words(milestone.state()), &milestone.done_means);
            format!(
                "- #{number} {title}: {state}. Reached when: {}",
                means.trim()
            )
        });
        let milestones: Vec<_> = milestones.collect();
        if !milestones.is_empty() {
            job += &format!("The milestones:\n\n{}\n\n", milestones.join("\n"));
        }
        if mission.lead().is_some() {
            let left = mission.left_behind.trim();
            job += "Somebody else has led the mission before you.";
            job += &match left {
                "" => " They have left nothing behind for you.\n\n".to_owned(),
                left => format!(" They leave this to you:\n\n{}\n\n", quote(left)),
            };
        }
        let course = workbench.course(mission);
        let item = match course {
            Some(Course::Milestone(milestone)) => Some(milestone),
            _ => workbench.item(mission.terms.goal),
        };
        let round = item.and_then(|item| item.part.as_ref()?.gate.rounds().last());
        let faults = round
            .map(|round| self.list_faults(round))
            .unwrap_or_default();
        if !faults.is_empty() {
            job +=
                &format!("Judges have found this wrong, and it is not mended yet:\n\n{faults}\n\n");
        }
        job += &match course {
            Some(Course::Milestone(milestone)) => format!(
                "Lead the mission through milestone #{}. `overview` says how its items stand.",
                milestone.number
            ),
            _ if faults.is_empty() => "Divide the goal into milestones, and lead the mission \
                                       through the first one."
                .into(),
            _ => "Add a milestone that mends this, and lead the mission through it.".into(),
        };
        job
    }

    /// What judges are told about a milestone, or about the goal, that is in their worktree.
    pub fn whole_job(&self, mission: &Mission, item: &Item, round: &Round) -> String {
        let is_goal = item.scope() == Some(Scope::Goal);
        let (number, title) = (item.number, item.title.trim());
        let what = if is_goal { "the goal" } else { "milestone" };
        let mut job = format!(
            "Judge whether {what} #{number}, **{title}**, is reached. It is if this is true: {}\n\n\
             All that was joined so far is in your worktree. `git diff {}..HEAD` shows what the \
             mission has changed since it began",
            item.done_means.trim(),
            mission.worktree.start,
        );
        let milestones = self.ledger.workbench().milestones_of(mission);
        let before = milestones
            .take_while(|it| it.id != item.id)
            .filter_map(|it| {
                let rounds = it.part.as_ref()?.gate.rounds();
                Some(rounds.last()?.work()?.commit.clone())
            });
        if let Some(before) = before.last().filter(|_| !is_goal) {
            job += &format!(", and `git diff {before}..HEAD` what has come with this milestone");
        }
        job += ".\n\n";
        job += &mission
            .terms
            .brief
            .as_ref()
            .map_or(String::new(), describe_brief);
        let lead = self.name_of(Party::Worker(round.by));
        job += &format!(
            "`{lead}`, who has led it, says:\n\n{}\n\n",
            quote(&round.report)
        );
        job
    }
}
