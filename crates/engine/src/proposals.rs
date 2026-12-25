//! How a mission begins. A bot says what it wants to begin with. The user has the last word on that
//! if they have something to approve or to mend, or have chosen the formation; a tool never does it
//! for them.

use mia_bridge::{FormationName, NewMission, Responder, ToolResult};
use mia_domain::{
    Act, Brief, Cancel, Formation, Hurdle, Item, ItemId, Leads, Mission, MissionId,
    MissionSettings, NeedsApproval, Project, Proposal, ProposalCommand, Refused, Requirement,
    ScriptError, Session, SessionId, Space, TeamSettings, Terms, TrustedFolder, WishedMission,
    Words, Worktree,
};
use mia_workflow::Answers;

use crate::{
    core::{Core, Receipt, new_id},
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
                        "End your turn now: mia wakes you at once, with the tools and the \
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
                self.add_mission(id, space, terms, worktree);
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
        self.forget_proposals(|other| other.space == space);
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

    fn wanted(&self, session: SessionId, new: &NewMission) -> Result<Wanted, String> {
        let workbench = self.ledger.workbench();
        let known = self.known(session).map_err(|error| error.to_string())?;
        let space = known.space().ok_or("This session has no bot.")?;
        self.require_no_mission(space)?;
        let goal = workbench.item(self.open_item(space, new.item)?);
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
        let teams: TeamSettings = self.setting(TeamSettings::NAME);
        let wished = known.wish.and_then(|wish| wish.team);
        let wished = wished.and_then(|id| teams.teams.iter().find(|team| team.id == id));
        let needs = formation.arrangement().needs_approval;
        let brief = || Brief {
            requirements: new.requirements.iter().cloned().map(Into::into).collect(),
            off_limits: new.off_limits.clone(),
        };
        let terms = Terms {
            goal: goal.id,
            formation,
            limits,
            duties,
            team: wished.or_else(|| teams.team(space.bot)).cloned(),
            brief: (needs == Some(NeedsApproval::Brief)).then(brief),
            script: (new.script.clone()).filter(|_| needs == Some(NeedsApproval::Script)),
            args: new.args.clone(),
        };
        if !terms.are_complete() {
            let missing = match needs {
                Some(NeedsApproval::Script) => {
                    "the script. Give it as `script`, or the name of a kept one as `kept_script`"
                }
                _ => {
                    "what must be true at the end. Give that as `requirements`, each with a \
                     `check` that says how anybody can tell"
                }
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
            waits: known.wish.is_some()
                || needs.is_some_and(|needs| {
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
        let (git, root) = (self.git(Cancel::new()), self.worktrees.clone());
        let plan = move || {
            let folder = folder.ok_or(Hurdle::NotTrusted)?;
            git.require_author(&folder)?;
            Ok(git.plan(&folder, id, &title, &root)?)
        };
        self.in_background(plan, then);
    }

    fn add_mission(&mut self, id: MissionId, space: Space, terms: Terms, worktree: Worktree) {
        let now = self.now();
        if let Some(goal) = self.ledger.edit::<Item>(terms.goal) {
            let _ = goal.proceed(now);
        }
        self.forget_proposals(|proposal| proposal.space == space);
        let mission = Mission::new(id, space, terms, worktree, now);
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
        let folder = match self.may_begin(id, &terms) {
            Ok((_, project)) => project.folder(),
            Err(why) => return self.acknowledge(Err(why), receipt),
        };
        self.plan_mission(id, title.clone(), folder, move |core, planned| {
            let begun = planned.map_err(Refused::Landing).and_then(|worktree| {
                // Much can have happened meanwhile.
                let (proposal, _) = core.may_begin(id, &terms)?;
                let (space, goal) = (proposal.space, terms.goal);
                if let Some(goal) = core.ledger.edit::<Item>(goal) {
                    goal.title = title.trim().into();
                    goal.done_means = done_means;
                }
                let lead = terms.formation.arrangement().lead;
                core.add_mission(id, space, terms, worktree);
                match lead {
                    Leads::Bot | Leads::Member => core.begin_item(goal),
                    Leads::Script => Ok(()),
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
        let project = proposal.space.project;
        let project = project.and_then(|project| workbench.project(project));
        Ok((proposal, project.ok_or(Refused::Gone)?))
    }

    /// The bot hears that the user does not want it like that, and what they want instead.
    fn dismiss(&mut self, id: MissionId, words: Words) -> Result<(), Refused> {
        let workbench = self.ledger.workbench();
        let proposal = workbench.proposal(id).ok_or(Refused::Gone)?;
        let goal = workbench.item(proposal.terms.goal).ok_or(Refused::Gone)?;
        let text = format!("~~#{} {}~~\n\n{}", goal.number, goal.title, words.text);
        let home = self.home(proposal.space)?;
        self.check_pictures(home, &words)?;
        self.ledger.delete_proposal(id);
        let text = text.trim_end().into();
        self.add_prompt(home, Words { text, ..words }, None)?;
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
        session
            .space()
            .filter(|space| space.project.is_some() && !session.is_worker())?;
        Some(format!(
            "\n\n(mia: the user wants a mission for this, in the formation `{}`. Create an item for \
             the goal and call `begin_mission`. It begins once they have agreed to it.)",
            wish.formation.name()
        ))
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

/// What the user has agreed to, to be added to what is said about the mission.
pub fn describe_brief(brief: &Brief) -> String {
    let mut text = String::from(". The user has agreed to this:");
    for Requirement { text: what, check } in &brief.requirements {
        text += &format!("\n  - must be true: {what} How to tell: {check}");
    }
    for what in &brief.off_limits {
        text += &format!("\n  - off limits: {what}");
    }
    text
}
