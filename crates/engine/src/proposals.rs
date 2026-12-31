//! How a mission begins. A bot says what it wants to begin with. The user has the last word on that
//! if they have something to approve or to mend, or have chosen the formation; a tool never does it
//! for them.

use mia_bridge::{FormationName, NewMission, Responder, ToolResult};
use mia_domain::{
    Act, Brief, Cancel, Formation, Gate, Hurdle, Item, ItemId, Kind, Leads, Mission, MissionId,
    MissionSettings, NeedsApproval, Part, Project, Proposal, ProposalCommand, Refused, Requirement,
    Scope, ScriptError, Session, SessionId, Space, Terms, TrustedFolder, WishedMission, Words,
    Worktree,
};
use mia_workflow::Answers;

use crate::{
    core::{Core, Receipt, new_id},
    tools::Told,
    workflows,
};

/// What a bot wants to begin.
struct Wanted {
    space: Space,
    goal: Item,
    terms: Terms,
    /// `None` as long as the user does not trust the project.
    folder: Option<TrustedFolder>,
    /// Whether the user has a say in it, even if nothing is in the way.
    waits: bool,
}

impl Core {
    /// Does what the user wants with a mission that a bot has proposed.
    pub fn proposal_command(&mut self, command: ProposalCommand, receipt: Receipt) {
        match command {
            ProposalCommand::Begin {
                proposal,
                title,
                done_means,
                terms,
            } => self.check_script((*terms).clone(), move |core, checked| match checked {
                Ok(()) => core.begin_proposed(proposal, title, done_means, *terms, receipt),
                Err(error) => core.acknowledge(Err(Refused::Script(error)), receipt),
            }),
            ProposalCommand::Dismiss { proposal, words } => {
                let dismissed = self.dismiss(proposal, words);
                self.acknowledge(dismissed, receipt);
            }
        }
    }

    /// A bot wants a mission.
    pub fn begin_mission(
        &mut self,
        session: SessionId,
        mut new: NewMission,
        answer: Responder<ToolResult>,
    ) {
        if let Some(name) = new.kept_script.take() {
            let space = self.known(session).ok().and_then(Session::space);
            let shelf = self.shelf(space);
            return self.in_background(
                move || shelf.read(&name),
                move |core, read| match read {
                    Ok(text) => {
                        new.script = Some(text);
                        core.begin_mission(session, new, answer);
                    }
                    Err(why) => {
                        let why = format!("Nothing was proposed: {why}.");
                        core.answer_call(session, Err(why), answer);
                    }
                },
            );
        }
        if let Some(told) = self.propose_change(session, &new) {
            return self.answer_call(session, told, answer);
        }
        let terms = match self.wanted(session, &new) {
            Ok(wanted) => wanted.terms,
            Err(why) => return self.answer_call(session, Err(why), answer),
        };
        self.check_script(terms, move |core, checked| match checked {
            Ok(()) => core.propose_mission(session, new, answer),
            Err(error) => {
                let why = format!("Nothing was proposed, because the script is wrong: {error}.");
                core.answer_call(session, Err(why), answer);
            }
        });
    }

    /// Runs the script of a mission, if one is to lead it, until it needs the first agents.
    fn check_script(
        &mut self,
        terms: Terms,
        then: impl FnOnce(&mut Self, Result<(), ScriptError>) + Send + 'static,
    ) {
        if terms.formation.arrangement().lead != Leads::Script {
            return then(self, Ok(()));
        }
        let program = self.program.clone();
        let run = move || workflows::run(&program, &terms, Answers::new()).map(drop);
        self.in_background(run, then);
    }

    /// A mission begins at once, or once the user has agreed.
    fn propose_mission(
        &mut self,
        session: SessionId,
        new: NewMission,
        answer: Responder<ToolResult>,
    ) {
        let Wanted { goal, folder, .. } = match self.wanted(session, &new) {
            Ok(wanted) => wanted,
            Err(why) => return self.answer_call(session, Err(why), answer),
        };
        let id = new_id();
        self.plan_mission(id, goal.title, folder, move |core, planned| {
            // Much can have happened meanwhile.
            let wanted = core.wanted(session, &new);
            let told = wanted.map(|wanted| core.begin_or_propose(session, id, wanted, planned));
            core.answer_call(session, told, answer);
        });
    }

    fn begin_or_propose(
        &mut self,
        session: SessionId,
        id: MissionId,
        wanted: Wanted,
        planned: Result<Worktree, Hurdle>,
    ) -> (Act, String) {
        let Wanted {
            space,
            goal,
            terms,
            waits,
            ..
        } = wanted;
        let number = goal.number;
        let hurdle = match planned {
            Ok(worktree) if !waits => {
                let then = match terms.formation.arrangement().lead {
                    Leads::Bot | Leads::Member => {
                        "End your turn now: Mia wakes you at once, with the tools and the \
                         instructions for leading it."
                    }
                    Leads::Script => {
                        "Its script leads it. What has come of it reaches you as a message, so end \
                         your turn unless you have something else to do."
                    }
                };
                let told = format!(
                    "The mission for #{number} has begun, on the branch `{}`. {then}",
                    worktree.branch
                );
                self.add_mission(id, space, session, terms, worktree);
                return (Act::Began(id), told);
            }
            planned => planned.err(),
        };
        let before = hurdle.as_ref().map_or(String::new(), |hurdle| {
            format!(" Before it can begin, only they can see to this, and not you: {hurdle}.")
        });
        let told = format!(
            "The user now sees the mission for #{number} and decides on it.{before} End your turn: \
             you hear how it goes on, or what they want instead."
        );
        self.forget_proposals(|other| other.session == session);
        self.ledger.add(Proposal {
            id,
            space,
            session,
            terms,
            hurdle,
            since: self.now(),
        });
        (Act::Proposed(id, goal.id), told)
    }

    /// A bot has worked out with the user that something else is to be true at the end of the
    /// mission that goes on for this item. `None` if there is none that the user has agreed to.
    fn propose_change(&mut self, session: SessionId, new: &NewMission) -> Option<Told> {
        let workbench = self.ledger.workbench();
        let space = workbench.session(session)?.space()?;
        let mission = workbench.mission_of_session(session)?;
        let goal = workbench.item(mission.terms.goal)?;
        if goal.number != new.item || mission.terms.brief.is_none() {
            return None;
        }
        let terms = Terms {
            brief: Some(brief(new)),
            ..mission.terms.clone()
        };
        if !terms.are_complete() {
            return Some(Err(format!("Nothing was proposed. Say {NO_BRIEF}.")));
        }
        let (id, goal) = (mission.id, goal.id);
        self.forget_proposals(|other| other.session == session);
        self.ledger.add(Proposal {
            id,
            space,
            session,
            terms,
            hurdle: None,
            since: self.now(),
        });
        let told = "The user now sees what is to change and decides on it. Until then the mission \
                    goes on as before. End your turn: you hear from them what they want instead, \
                    if they do not agree.";
        Some(Ok((Act::Proposed(id, goal), told.into())))
    }

    /// The user agrees to what is to change in a mission that goes on.
    fn change_mission(
        &mut self,
        id: MissionId,
        title: String,
        done_means: String,
        terms: Terms,
    ) -> Result<(), Refused> {
        self.may_begin(id, &terms)?;
        let mission = self.ledger.edit::<Mission>(id).ok_or(Refused::Gone)?;
        (mission.terms.brief, mission.terms.limits) = (terms.brief, terms.limits);
        let lead = mission.lead().map(|lead| lead.session);
        let changed = mission.terms.brief.as_ref().map(describe_brief);
        if let Some(goal) = self.ledger.edit::<Item>(terms.goal) {
            goal.title = title.trim().into();
            goal.done_means = done_means;
        }
        self.forget_proposals(|proposal| proposal.id == id);
        // Whatever was said about the whole was about something else.
        self.withdraw_work(terms.goal);
        let is_leading = |lead: &SessionId| self.known(*lead).is_ok_and(Session::has_open_job);
        if let Some(lead) = lead.filter(is_leading) {
            let text = format!(
                "The user has changed what is to be true at the end. This takes the place of what \
                 you were told before:\n\n{}See what it means for the milestones and for whoever \
                 is at work, and tell them.",
                changed.unwrap_or_default()
            );
            self.tell_member(lead, Kind::Job, text, None, None);
        }
        self.stirred = true;
        Ok(())
    }

    fn wanted(&self, session: SessionId, new: &NewMission) -> Result<Wanted, String> {
        let workbench = self.ledger.workbench();
        let known = self.known(session).map_err(|error| error.to_string())?;
        let space = known.space().ok_or("This session has no bot.")?;
        self.require_no_mission(session)?;
        let goal = workbench.item(self.open_item_for(session, new.item)?);
        let goal = goal.ok_or("The item is gone.")?.clone();
        let project = space.project.and_then(|project| workbench.project(project));
        let project = project.ok_or(
            "Nothing was begun: a mission belongs to a project, and here you work for none. Ask \
             the user to talk to you about it in the project.",
        )?;

        let by_script = new.script.as_ref().map(|_| FormationName::Workflow);
        let named = new.formation.or(by_script).map(Into::into);
        let formation = formation(named, known.wish)?;
        let MissionSettings { limits, duties } = self.setting(MissionSettings::NAME);
        let needs = formation.arrangement().needs_approval;
        let terms = Terms {
            goal: goal.id,
            formation,
            limits,
            duties,
            team: None,
            brief: (needs == Some(NeedsApproval::Brief)).then(|| brief(new)),
            script: (new.script.clone()).filter(|_| needs == Some(NeedsApproval::Script)),
            args: new.args.clone(),
            permission: None,
        };
        if !terms.are_complete() {
            let missing = match needs {
                Some(NeedsApproval::Script) => {
                    "the script. Give it as `script`, or the name of a kept one as `kept_script`"
                }
                _ => NO_BRIEF,
            };
            return Err(format!(
                "Nothing was proposed: in the formation `{}` the user first approves {missing}.",
                formation.name()
            ));
        }
        Ok(Wanted {
            space,
            goal,
            folder: project.folder(),
            waits: needs.is_some_and(|needs| {
                needs == NeedsApproval::Brief || !workbench.has_run_script(&terms)
            }),
            terms,
        })
    }

    /// Chooses the branch of a mission, or finds what keeps that from beginning in this project.
    fn plan_mission(
        &mut self,
        id: MissionId,
        title: String,
        folder: Option<TrustedFolder>,
        then: impl FnOnce(&mut Self, Result<Worktree, Hurdle>) + Send + 'static,
    ) {
        let (git, root) = (self.git(Cancel::new()), self.worktrees.root().to_owned());
        let plan = move || {
            let folder = folder.ok_or(Hurdle::NotTrusted)?;
            git.require_author(&folder)?;
            Ok(git.plan(&folder, id, &title, &root)?)
        };
        self.in_background(plan, then);
    }

    fn add_mission(
        &mut self,
        id: MissionId,
        space: Space,
        host: SessionId,
        terms: Terms,
        worktree: Worktree,
    ) {
        let now = self.now();
        let duties = terms.formation.arrangement().goal_gate;
        if let Some(goal) = self.ledger.edit::<Item>(terms.goal) {
            goal.session = Some(host);
            let _ = goal.proceed(now);
            goal.part = (!duties.is_empty()).then(|| {
                let gate = Gate::new(duties.iter().cloned());
                Part::whole(id, Scope::Goal, Vec::new(), gate)
            });
        }
        self.forget_proposals(|proposal| proposal.session == host || proposal.id == id);
        let mission = Mission::new(id, space, host, terms, worktree, now);
        self.ledger.add(mission.clone());
        self.renew_lead(&mission);
    }

    fn begin_proposed(
        &mut self,
        id: MissionId,
        title: String,
        done_means: String,
        terms: Terms,
        receipt: Receipt,
    ) {
        if title.trim().is_empty() {
            return self.acknowledge(Err(Refused::Empty), receipt);
        }
        let mission = self.ledger.workbench().mission(id);
        if mission.is_some_and(|mission| !mission.is_over()) {
            let changed = self.change_mission(id, title, done_means, terms);
            return self.acknowledge(changed, receipt);
        }
        let folder = match self.may_begin(id, &terms) {
            Ok((_, project)) => project.folder(),
            Err(why) => return self.acknowledge(Err(why), receipt),
        };
        self.plan_mission(id, title.clone(), folder, move |core, planned| {
            let begun = planned.map_err(Refused::Landing).and_then(|worktree| {
                // Much can have happened meanwhile.
                let (proposal, _) = core.may_begin(id, &terms)?;
                let (space, host, goal) = (proposal.space, proposal.session, terms.goal);
                if let Some(goal) = core.ledger.edit::<Item>(goal) {
                    goal.title = title.trim().into();
                    goal.done_means = done_means;
                    goal.session = Some(host);
                }
                let lead = terms.formation.arrangement().lead;
                core.add_mission(id, space, host, terms, worktree);
                match lead {
                    Leads::Bot => core.begin_item_in(goal, host),
                    // Neither the bot nor a script begins the item on its own.
                    Leads::Member | Leads::Script => Ok(()),
                }
            });
            core.acknowledge(begun, receipt);
        });
    }

    /// The proposal and its project, if its mission can begin like this.
    fn may_begin(&self, id: MissionId, terms: &Terms) -> Result<(&Proposal, &Project), Refused> {
        let workbench = self.ledger.workbench();
        let proposal = workbench.proposal(id);
        let proposal = proposal.filter(|proposal| proposal.terms.goal == terms.goal);
        let proposal = proposal.ok_or(Refused::Gone)?;
        if !terms.are_complete() {
            return Err(Refused::Empty);
        }
        if workbench.is_paused(proposal.space) {
            return Err(Refused::BotPaused);
        }
        if workbench.session(proposal.session).is_none() {
            return Err(Refused::Gone);
        }
        let changing = workbench.mission(id).is_some_and(|m| !m.is_over());
        if !changing && workbench.mission_of_session(proposal.session).is_some() {
            return Err(Refused::InMission);
        }
        let project = proposal.space.project;
        let project = project.and_then(|project| workbench.project(project));
        Ok((proposal, project.ok_or(Refused::Gone)?))
    }

    /// The bot hears that the user does not want it like that, and what they want instead.
    fn dismiss(&mut self, id: MissionId, words: Words) -> Result<(), Refused> {
        let (target, number, title) = {
            let workbench = self.ledger.workbench();
            let proposal = workbench.proposal(id).ok_or(Refused::Gone)?;
            let goal = workbench.item(proposal.terms.goal).ok_or(Refused::Gone)?;
            let target = workbench
                .session(proposal.session)
                .map(|s| s.id)
                .ok_or(proposal.space);
            (target, goal.number, goal.title.clone())
        };
        let target = match target {
            Ok(session) => session,
            Err(space) => self.home(space)?,
        };
        let text = format!("~~#{number} {title}~~\n\n{}", words.text);
        self.take_pictures(target, &words)?;
        self.ledger.delete_proposal(id);
        let text = text.trim_end().into();
        self.add_prompt(target, Words { text, ..words }, None)?;
        Ok(())
    }

    pub fn forget_proposals(&mut self, are: impl Fn(&Proposal) -> bool) {
        let proposals = self.ledger.workbench().proposals.iter();
        let gone: Vec<_> = proposals.filter(|it| are(it)).map(|it| it.id).collect();
        for proposal in gone {
            self.ledger.delete_proposal(proposal);
        }
    }

    /// What a bot has to know of the proposal that waits, to be added to what is said about its
    /// item.
    pub fn describe_proposal(&self, goal: ItemId) -> String {
        let mut proposals = self.ledger.workbench().proposals.iter();
        let proposal = proposals.find(|proposal| proposal.terms.goal == goal);
        proposal.map_or(String::new(), |proposal| {
            let formation = proposal.terms.formation.name();
            format!(", and the user has yet to decide on your mission for it (`{formation}`)")
        })
    }

    /// What a bot has to know of how the user wants to have something worked on, if it could begin
    /// a mission.
    pub fn describe_wish(&self, session: &Session, wish: WishedMission) -> Option<String> {
        self.ledger
            .workbench()
            .can_start_mission(session.id)
            .then(|| {
                let agree = match wish.formation.arrangement().needs_approval {
                    Some(_) => " It begins once they have agreed to it.",
                    None => "",
                };
                format!(
                    "\n\n(Mia: the user wants a mission for this, in the formation `{}`. Create \
                     an item for the goal and call `begin_mission`.{agree})",
                    wish.formation.name()
                )
            })
    }
}

/// What a mission lacks that the user has to agree to.
const NO_BRIEF: &str = "what must be true at the end. Give that as `requirements`, each with a \
                        `check` that says how anybody can tell";

fn brief(new: &NewMission) -> Brief {
    Brief {
        requirements: new.requirements.iter().cloned().map(Into::into).collect(),
        off_limits: new.off_limits.clone(),
    }
}

/// How a mission is arranged that the bot wants like this, and the user like that.
fn formation(wanted: Option<Formation>, wish: Option<WishedMission>) -> Result<Formation, String> {
    match (wanted, wish.map(|wish| wish.formation)) {
        (Some(wanted), Some(wished)) if wanted != wished => Err(format!(
            "Nothing was proposed: the user has chosen the formation `{}` for this. Propose that. \
             If another one suits the goal better, tell them why.",
            wished.name()
        )),
        (wanted, wished) => Ok(wished.or(wanted).unwrap_or(Formation::Orchestrator)),
    }
}

/// What the user has agreed to, for an agent to read.
pub fn describe_brief(brief: &Brief) -> String {
    let requirements = brief.requirements.iter().zip(1..);
    let requirements = requirements.map(|(Requirement { text, check }, number)| {
        let (text, check) = (text.trim(), check.trim());
        format!("{number}. {text} To be checked like this: {check}")
    });
    let off_limits = brief.off_limits.iter();
    let off_limits = off_limits.map(|it| format!("- off limits: {}", it.trim()));
    let lines: Vec<_> = requirements.chain(off_limits).collect();
    format!("The user has agreed to this:\n\n{}\n\n", lines.join("\n"))
}
