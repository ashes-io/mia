//! Missions: several agents that work at one goal, on a branch of its own. One of them leads and
//! hands out the parts. mia keeps the order in which they begin, joins what is through, and sees to it
//! that it goes on until the goal is reached or the user is asked.

use std::{iter, path::PathBuf};

use jiff::SignedDuration;
use mia_bridge::{NewMember, NewPart, Responder, ToolResult};
use mia_domain::{
    Act, AgentChoice, CommitId, Course, Delivery, Duty, Ending, Extent, Fate, Gate, Hurdle, Item,
    ItemId, ItemState, Kind, Landing, LandingState, Limits, Loss, Manner, Member, Message, Mission,
    MissionCommand, MissionId, MissionLimits, MissionState, NoReport, Nudge, Outcome, Part, Party,
    PermissionMode, Refused, Role, Scope, Session, SessionId, SessionState, Space, Stage,
    Standstill, Terms, Usage, Verdict, Worktree,
};
use mia_git::{Error, Git};

use crate::{
    bots::is_same_name,
    core::{Core, Receipt, new_id},
    instructions::Membership,
    judging::place_to_judge,
    messages::held,
    proposals::describe_brief,
    staff::{Found, Handoff, JobSender, Preference},
    templates::gist,
    tools::Told,
    workers::open_jobs,
    workflows::last_words,
};

/// After this time mia tries once more what only the user could mend.
const TRY_AGAIN: SignedDuration = SignedDuration::from_mins(1);

/// Where a mission needs somebody.
#[derive(Clone)]
pub struct Place {
    pub mission: MissionId,
    pub duty: Duty,
    /// What the member is to be called, if nobody has that name yet.
    pub name: String,
    pub item: Option<ItemId>,
    /// Whose work it goes on with, and why that one does not.
    pub after: Option<(SessionId, NoReport)>,
    pub template: Option<String>,
    pub task_hint: String,
}

/// What happened to the branch of a mission when it closed.
pub enum ClosedMission {
    NoChanges,
    Merged {
        commit: CommitId,
        target: Option<String>,
    },
    Unmerged {
        name: String,
        hurdle: Option<Hurdle>,
    },
}

enum BranchOutcome {
    NoChanges,
    Merged {
        commit: CommitId,
        extent: Extent,
        target: Option<String>,
    },
    Unmerged {
        extent: Extent,
        target: Option<String>,
        hurdle: Option<Hurdle>,
    },
}

impl Core {
    /// Does what the user wants with a mission.
    pub fn mission_command(&mut self, command: MissionCommand, receipt: Receipt) {
        use MissionCommand::*;
        let id = match &command {
            Continue(id)
            | Stop(id)
            | Cancel(id)
            | SetTeam(id, _)
            | SetLimits(id, _)
            | SetPermission(id, _) => Some(*id),
            Reassign { member, .. } => {
                let mission = self.ledger.workbench().mission_of(*member);
                mission.map(|mission| mission.id)
            }
        };
        let is_open = |id: &MissionId| {
            let mission = self.ledger.workbench().mission(*id);
            mission.is_some_and(|mission| !mission.is_over())
        };
        let Some(id) = id.filter(is_open) else {
            return self.acknowledge(Err(Refused::Gone), receipt);
        };
        let done = match command {
            Continue(_) => {
                self.let_mission_go_on(id);
                Ok(())
            }
            Stop(_) => {
                self.stop_mission(id);
                Ok(())
            }
            SetTeam(_, team) => {
                if let Some(mission) = self.ledger.edit::<Mission>(id) {
                    mission.terms.team = Some(team);
                }
                Ok(())
            }
            SetLimits(_, limits) => {
                self.set_mission_limits(id, limits);
                Ok(())
            }
            SetPermission(_, permission) => {
                self.let_members_do(id, permission);
                Ok(())
            }
            Reassign { member, runs } => self.reassign(member, runs),
            Cancel(_) if self.is_joining(id) || self.worktrees.is_closing(id) => {
                Err(Refused::AtWork)
            }
            Cancel(_) => {
                self.stop_mission(id);
                return self.close_mission(id, Ending::Canceled, move |core, _| {
                    core.acknowledge(Ok(()), receipt);
                });
            }
        };
        self.acknowledge(done, receipt);
    }

    fn let_members_do(&mut self, id: MissionId, permission: PermissionMode) {
        let Some(mission) = self.ledger.edit::<Mission>(id) else {
            return;
        };
        mission.terms.permission = Some(permission);
        let members = mission.members.iter();
        let wanted = members.map(|member| (member.session, permission)).collect();
        self.let_workers_do(wanted);
    }

    /// Interrupts all members, and lets nobody begin until the user wants it.
    fn stop_mission(&mut self, id: MissionId) {
        let now = self.now();
        let Some(mission) = self.ledger.edit::<Mission>(id) else {
            return;
        };
        mission.stop(now);
        self.stirred = true;
        for member in mission.members.clone() {
            if self.is_in_turn_soon(member.session) {
                let _ = self.interrupt(member.session);
            }
        }
    }

    /// The user has said something in a session. If that leads a mission, this goes on with it,
    /// whatever has kept it from that.
    pub fn user_spoke_to_lead(&mut self, session: SessionId) {
        let workbench = self.ledger.workbench();
        let mission = workbench
            .session(session)
            .and_then(|session| workbench.mission_led_from(session));
        match mission.map(|mission| (mission.id, mission.is_at_work())) {
            Some((id, false)) => self.let_mission_go_on(id),
            Some((id, true)) => {
                let _ = self.ledger.edit::<Mission>(id).map(Mission::stir);
            }
            None => {}
        }
    }

    /// Whatever has kept a mission from going on, the user wants it to. Members that were
    /// interrupted take up their jobs again.
    pub fn let_mission_go_on(&mut self, id: MissionId) {
        let now = self.now();
        let Some(mission) = self.ledger.edit::<Mission>(id) else {
            return;
        };
        mission.go_on(now);
        let members = mission.members.clone();
        self.joins_due.remove(&id);
        self.stirred = true;
        let judged: Vec<_> = self
            .ledger
            .workbench()
            .mission(id)
            .into_iter()
            .flat_map(|mission| self.ledger.workbench().judged_in(mission))
            .map(|item| item.id)
            .collect();
        for item in judged {
            let is_whole = self
                .ledger
                .workbench()
                .item(item)
                .is_some_and(Item::is_whole);
            if let Some(item) = self.ledger.edit::<Item>(item)
                && let Some(part) = &mut item.part
            {
                part.gate.ask_again();
                if is_whole && part.gate.stage() == Stage::Undecided {
                    part.gate.begin_anew();
                }
            }
        }
        self.nudge_interrupted(&members);
    }

    fn set_mission_limits(&mut self, id: MissionId, limits: MissionLimits) {
        let now = self.now();
        let Some(mission) = self.ledger.edit::<Mission>(id) else {
            return;
        };
        let may_go_on = mission.set_limits(limits, now);
        let members = mission.members.clone();
        self.stirred = true;
        if may_go_on {
            self.nudge_interrupted(&members);
        }
    }

    fn nudge_interrupted(&mut self, members: &[Member]) {
        let was_interrupted = |session: &Session| {
            session.has_open_job()
                && session.state == SessionState::Idle(Some(Outcome::Interrupted))
        };
        for Member { session, .. } in members {
            if self.known(*session).is_ok_and(was_interrupted)
                && self.connection(*session).is_some()
            {
                self.send_nudge(*session, Nudge::GoOn);
            }
        }
    }

    pub fn require_no_mission(&self, session: SessionId) -> Result<(), String> {
        let workbench = self.ledger.workbench();
        let Some(mission) = workbench.mission_of_session(session) else {
            return Ok(());
        };
        let goal = workbench
            .item(mission.terms.goal)
            .map_or(0, |item| item.number);
        Err(if mission.workflow.is_some() {
            format!(
                "Nothing was begun: the workflow for #{goal} goes on here. You hear when it is \
                 over. Only the user can end it before."
            )
        } else {
            format!(
                "Nothing was begun: the mission for #{goal} goes on here, and another one can only \
                 begin when that is over."
            )
        })
    }

    /// A bot session that leads a mission has other tools and instructions than before and after
    /// that, so its program starts again once it is idle.
    pub fn renew_lead(&mut self, mission: &Mission) {
        self.stirred = true;
        if mission.workflow.is_some() {
            return;
        }
        let host = self
            .ledger
            .workbench()
            .mission_owner_session(mission)
            .map(|session| session.id);
        if let Some(program) = host.and_then(|host| self.programs.get_mut(&host)) {
            program.outdated = true;
        }
    }

    /// The mission that is led from this session.
    pub fn led_mission(&self, lead: SessionId) -> Result<&Mission, String> {
        let session = self.known(lead).map_err(|error| error.to_string())?;
        let mission = self.ledger.workbench().mission_led_from(session);
        mission.ok_or_else(|| "Nothing was done: you lead no mission here.".into())
    }

    pub fn add_member(&mut self, lead: SessionId, new: NewMember, answer: Responder<ToolResult>) {
        let NewMember {
            name,
            duty,
            task,
            item,
            who,
            template,
        } = new;
        let hint = gist(&name, &task);
        let place =
            move |core: &Self| core.new_place(lead, &name, &duty, item, template.clone(), &hint);
        self.fill(lead, place, who, task, answer);
    }

    /// Gives the work of a member to a fresh one, which finds everything as the other has left it.
    pub fn replace_member(
        &mut self,
        lead: SessionId,
        name: String,
        who: Option<u32>,
        task: String,
        answer: Responder<ToolResult>,
    ) {
        let hint = gist(&name, &task);
        let place = move |core: &Self| {
            let mission = core.led_mission(lead)?;
            let workbench = core.ledger.workbench();
            let old = mission
                .members
                .iter()
                .filter_map(|member| workbench.session(member.session))
                .find(|worker| is_same_name(&worker.title, &name))
                .ok_or_else(|| format!("You have no worker `{name}`. `overview` lists them."))?;
            let mut place = core.place_of(old.id, NoReport::StoppedByBot)?;
            place.task_hint.clone_from(&hint);
            Ok(place)
        };
        self.fill(lead, place, who, task, answer);
    }

    /// Gives a job to somebody who can do it. To find that out can take a while in which much can
    /// happen, so the `place` is looked at once more after that.
    fn fill(
        &mut self,
        lead: SessionId,
        place: impl Fn(&Self) -> Result<Place, String> + Send + 'static,
        number: Option<u32>,
        task: String,
        answer: Responder<ToolResult>,
    ) {
        let here = match place(self) {
            Ok(here) => here,
            Err(why) => return self.answer_call(lead, Err(why), answer),
        };
        let preference = number.map_or(Preference::First, Preference::EntryNumber);
        self.select_for(&here, preference, move |core, found| {
            let told = found
                .map_err(|why| format!("Nothing was done: {why}."))
                .and_then(|found| core.join_mission(lead, place(core)?, found, task));
            core.answer_call(lead, told, answer);
        });
    }

    /// The agent of a member does not get on with the job: it has reached its usage limit, or keeps
    /// failing. If somebody else in the team can work, they do it. Otherwise the member waits.
    pub fn hand_on(&mut self, member: SessionId) {
        let place = move |core: &Self| {
            let session = core.known(member).ok()?;
            let why = session.gives_way(core.now())?;
            let mission = core.ledger.workbench().mission_of(member)?;
            let place = match core.item_before(member) {
                Some(item) => place_to_judge(mission, item, &mission.member(member)?.duty),
                None => core.place_of(member, why).ok()?,
            };
            (session.has_open_job() && mission.is_at_work()).then_some((place, why))
        };
        let Some((here, _)) = place(self) else {
            return;
        };
        self.select_for(&here, Preference::First, move |core, found| {
            let Some(((place, why), found)) = place(core).zip(found.ok()) else {
                return;
            };
            let workbench = core.ledger.workbench();
            let mission = workbench.mission(place.mission);
            let fails = mission.is_some_and(|it| workbench.keeps_failing(&found.runs.agent, it));
            if fails || found.waits_until.is_some() {
                return;
            }
            match place.after {
                Some(_) => _ = core.go_on_with_job(place, found),
                None => {
                    // The user is only asked when nobody is left who could judge.
                    if let Some(gate) = place.item.and_then(|item| core.gate(item)) {
                        gate.ask_again();
                    }
                    core.excuse_judge(member, why);
                }
            }
        });
    }

    /// The user gives the work of a member to another agent.
    fn reassign(&mut self, worker: SessionId, runs: AgentChoice) -> Result<(), Refused> {
        if self.item_before(worker).is_some() {
            return self.reassign_judge(worker, runs);
        }
        let why = self.known(worker)?.gives_way(self.now());
        let place = self.place_of(worker, why.unwrap_or(NoReport::StoppedByUser));
        let place = place.map_err(|_| Refused::AtWork)?;
        self.mode(&runs.agent, None)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let target = place.clone();
        self.select_for(&place, Preference::Exact(runs), move |core, found| {
            let done = found
                .ok()
                .and_then(|found| core.go_on_with_job(target, found));
            let _ = tx.send(done);
        });
        rx.try_recv().ok().flatten().ok_or(Refused::Gone)
    }

    /// Somebody goes on with the job of a member, without a word of whoever leads.
    fn go_on_with_job(&mut self, place: Place, found: Found) -> Option<()> {
        let workbench = self.ledger.workbench();
        let old = workbench.session(place.after?.0)?;
        let lead = match workbench.superior(old)? {
            Party::Bot(space) => workbench.home(space)?.id,
            Party::Session(lead) | Party::Worker(lead) => lead,
        };
        let (old, name) = (old.id, old.title.clone());
        let to_it = |message: &&Message| message.to == Party::Worker(old);
        let is_job = |message: &&Message| message.kind == Kind::Job;
        let job = workbench.messages.iter().filter(to_it).rfind(is_job)?;
        let since = workbench.messages.iter().filter(to_it);
        let since = since.filter(|message| message.id > job.id);
        let since: String = since.map(|it| format!("\n- {}", it.text)).collect();
        let job = job.text.clone();
        let limits: Limits = self.setting(Limits::NAME);
        let latest = self.latest(old, None).unwrap_or_default();
        let mut news = format!(
            "Mia: `{name}` has begun with this job and does not go on with it. You do, in its \
             worktree, where everything is as it was left, committed or not. See what is there \
             before you change anything."
        );
        if !since.is_empty() {
            news += &format!("\n\nAfter the job it was told this:\n{since}");
        }
        news += &format!("\n\nThis is what it has said and done last:\n{latest}");
        self.join_mission(lead, place, found, job).ok()?;
        let fresh = self.ledger.workbench().sessions.last()?.id;
        let end = news.floor_char_boundary(limits.text_bytes);
        let note = news[..end].into();
        let _ = self.post(lead, Party::Worker(fresh), Kind::Note, note, None);
        Some(())
    }

    /// A place for one more member in the mission that is led from a session.
    fn new_place(
        &self,
        lead: SessionId,
        name: &str,
        duty: &str,
        item: Option<u32>,
        template: Option<String>,
        task_hint: &str,
    ) -> Result<Place, String> {
        let mission = self.led_mission(lead)?;
        let duty = duty_named(mission, duty)?;
        let item = item.map(|number| self.open_item_for(lead, number));
        let item = item.transpose()?;
        if duty.manner(&mission.terms.duties) == Manner::Changes {
            self.require_free_part(mission, item)?;
        }
        Ok(Place {
            mission: mission.id,
            duty,
            name: name.into(),
            item,
            after: None,
            template,
            task_hint: task_hint.into(),
        })
    }

    /// The place of a member, for somebody who goes on in its worktree.
    fn place_of(&self, old: SessionId, reason: NoReport) -> Result<Place, String> {
        let workbench = self.ledger.workbench();
        let old = workbench.session(old).ok_or("The member is gone.")?;
        let name = &old.title;
        let mission = workbench.mission_of(old.id).filter(|it| !it.is_over());
        let (mission, member) = mission
            .and_then(|mission| Some((mission, mission.member(old.id)?)))
            .ok_or_else(|| format!("Nothing was done: `{name}` is no member of the mission."))?;
        let item = old.item().and_then(|item| workbench.item(item));
        let part = item.and_then(|item| item.part.as_ref());
        let busy_here = old.worktree.is_some() && self.worktrees.is_busy(old.id);
        if busy_here || part.is_some_and(|part| part.gate.is_passed()) {
            return Err(format!(
                "Nothing was done: Mia is just joining the work of `{name}`."
            ));
        }
        if self.item_before(old.id).is_some() {
            return Err(format!(
                "Nothing was done: `{name}` judges something for Mia. If it gets nowhere, stop it \
                 with `stop_worker`, and Mia asks somebody else."
            ));
        }
        if let Some(item) = item.filter(|item| item.is_closed()) {
            return Err(format!("Nothing was done: #{} is closed.", item.number));
        }
        // One after the other has taken over from the first.
        let before = |member: &&Member| mission.member(member.takes_over?);
        let first = iter::successors(Some(member), before).last();
        let first = first.and_then(|first| self.known(first.session).ok());
        Ok(Place {
            mission: mission.id,
            duty: member.duty.clone(),
            name: first.map_or(name, |first| &first.title).clone(),
            item: old.item(),
            after: Some((old.id, reason)),
            template: old.template.clone(),
            task_hint: name.clone(),
        })
    }

    /// Whoever changes something does it for an item that nobody else works on.
    fn require_free_part(&self, mission: &Mission, item: Option<ItemId>) -> Result<(), String> {
        let item = item.and_then(|item| self.ledger.workbench().item(item));
        let is_part = |item: &&Item| {
            let part = item.part.as_ref();
            part.is_some_and(|part| part.mission == mission.id)
        };
        let item = item.filter(is_part).ok_or(
            "Nothing was done: whoever changes something needs an item of the mission. Create \
             one with `add_part`, with the paths that belong to it, and give its number.",
        )?;
        match self.unjoined(item.id) {
            Some(other) => Err(format!(
                "Nothing was done: `{}` works on #{} already. To have somebody else go on with \
                 that, use `replace_member`.",
                other.title, item.number
            )),
            None => Ok(()),
        }
    }

    /// Adds a member with its job, which it begins as soon as it can.
    fn join_mission(&mut self, lead: SessionId, place: Place, found: Found, task: String) -> Told {
        let Place {
            mission: id,
            duty,
            name,
            item,
            after,
            template,
            task_hint,
        } = place;
        let takes_over = after.map(|(old, _)| old);
        let hint = if task_hint.trim().is_empty() {
            gist(&name, &task)
        } else {
            gist(&task_hint, &task)
        };
        let drafted = self.draft_member(
            crate::staff::MemberSpec {
                mission: id,
                name: &name,
                duty,
                item,
                takes_over,
                template: template.as_deref(),
                task_hint: &hint,
            },
            found,
        )?;
        let title = drafted.session.title.clone();
        let handoff = after.map(|(old, reason)| Handoff::TakeOver { old, reason });
        let posted = self
            .enroll_member(id, drafted, JobSender::Session(lead), task, item, handoff)
            .map_err(|why| {
                if why.starts_with("The ") {
                    why
                } else {
                    format!("Nothing was done: {why}.")
                }
            })?;
        let workbench = self.ledger.workbench();
        let item = item.and_then(|item| workbench.item(item));
        let before: Vec<_> = item
            .into_iter()
            .flat_map(|item| workbench.still_before(item))
            .map(|item| format!("#{}", item.number))
            .collect();
        let begins = if before.is_empty() {
            "has the job".to_owned()
        } else {
            format!("begins as soon as this is done: {}", before.join(", "))
        };
        let told = format!(
            "`{title}` {begins}. Its report will come to you as a message, so end your turn unless \
             you have something else to do."
        ) + held(posted.admission)
            + self.waits_for_user(id);
        Ok((Act::Sent(posted.id), told))
    }

    /// What whoever leads has to know while the mission is stopped.
    fn waits_for_user(&self, mission: MissionId) -> &'static str {
        let mission = self.ledger.workbench().mission(mission);
        match mission.map(Mission::state) {
            Some(MissionState::Stopped(_)) => {
                " For now everything waits: the mission is stopped until the user lets it go on. \
                 End your turn."
            }
            _ => "",
        }
    }

    /// Whether a member has to wait, whatever there is for it to read: for those who come before
    /// it, for the one it takes over from, or for the user.
    pub fn is_held(&self, session: &Session) -> bool {
        let workbench = self.ledger.workbench();
        let Some(mission) = workbench.mission_of(session.id) else {
            return false;
        };
        let member = mission.member(session.id);
        let other = member.and_then(|member| member.takes_over);
        matches!(mission.state(), MissionState::Stopped(_))
            || other.is_some_and(|other| self.programs.contains_key(&other))
            || self.has_others_before(session)
    }

    /// Whether a member cannot begin before others are done.
    fn has_others_before(&self, session: &Session) -> bool {
        let workbench = self.ledger.workbench();
        let has_begun = session.worktree.is_some() || !session.has_open_job();
        let item = session.item().filter(|_| !has_begun);
        let item = item.and_then(|item| workbench.item(item));
        item.is_some_and(|item| workbench.still_before(item).next().is_some())
    }

    /// Whether the mission of a member lets one more work now.
    pub fn has_place(&self, session: SessionId) -> bool {
        let Some(mission) = self.ledger.workbench().mission_of(session) else {
            return true;
        };
        let Some(limit) = mission.terms.limits.members else {
            return true;
        };
        let others = mission.members.iter().map(|member| member.session);
        let at_work = others.filter(|other| *other != session && self.is_at_work(*other));
        at_work.count() < limit
    }

    /// An agent has used these tokens. If it takes part in a mission or leads one, they count there.
    pub fn use_tokens(&mut self, session: SessionId, usage: &Usage) {
        let workbench = self.ledger.workbench();
        let mission = workbench
            .session(session)
            .and_then(|known| match known.role {
                Role::Home(_) | Role::Run { .. } => workbench.mission_led_from(known),
                _ => workbench.mission_of(session),
            });
        let mission = mission.map(|mission| mission.id);
        if let Some(mission) = mission.and_then(|mission| self.ledger.edit::<Mission>(mission)) {
            mission.use_tokens(session, usage);
        }
    }

    /// Whoever leads, or the user, says that an item of a mission is good. If something has to be
    /// joined first, this returns whose work that is, and the item is done after that.
    pub fn pass(&mut self, id: ItemId) -> Result<Option<SessionId>, Refused> {
        let now = self.now();
        let workbench = self.ledger.workbench();
        if workbench.item(id).is_some_and(|item| self.is_judged(item)) {
            return Err(Refused::NotJudged);
        }
        let jobs = open_jobs(workbench, id);
        let worker = self.unjoined(id).map(|worker| worker.id);
        self.stirred = true;
        let item = self.ledger.edit::<Item>(id).ok_or(Refused::Gone)?;
        let passed = match (worker, &mut item.part) {
            (Some(worker), Some(part)) if jobs == 0 => {
                part.gate.accept().map_err(|_| Refused::NotJudged)?;
                Some(worker)
            }
            _ => {
                item.finish(jobs, now)?;
                None
            }
        };
        let mission = item.part.as_ref().map(|part| part.mission);
        if let Some(mission) = mission.and_then(|it| self.ledger.edit::<Mission>(it)) {
            mission.stir();
        }
        Ok(passed)
    }

    /// Whoever has changed something for an item of a mission that is not joined yet.
    fn unjoined(&self, item: ItemId) -> Option<&Session> {
        let workbench = self.ledger.workbench();
        workbench.workers(item).find(|worker| {
            let mission = workbench.mission_of(worker.id).filter(|it| !it.is_over());
            let manner = mission.and_then(|it| Some(it.manner(it.member(worker.id)?)));
            manner == Some(Manner::Changes) && (worker.has_open_job() || worker.worktree.is_some())
        })
    }

    pub fn add_part(&mut self, lead: SessionId, new: NewPart) -> Told {
        let mission = self.led_mission(lead)?;
        let milestone = match self.ledger.workbench().course(mission) {
            None => None,
            Some(Course::Milestone(milestone)) => Some(milestone.id),
            Some(_) => {
                return Err(
                    "Nothing was created: every item belongs to a milestone, and there is none \
                     that is open. Add one with `add_milestone`."
                        .into(),
                );
            }
        };
        let space = mission.space;
        let owner_session = self
            .ledger
            .workbench()
            .mission_owner_session(mission)
            .map(|session| session.id);
        let judges = new.judges.iter().map(|name| duty_named(mission, name));
        let judges = judges.collect::<Result<_, _>>()?;
        let gate = mission.gate(judges);
        let mission = mission.id;
        let after = new
            .after
            .iter()
            .map(|number| self.own_item_for(lead, *number));
        let after = after.collect::<Result<_, _>>()?;
        let id = new_id();
        let part = gate.and_then(|gate| Part::new(mission, after, new.owns, gate));
        let part = part.and_then(|mut part| {
            part.scope = Scope::Work { milestone };
            self.ledger.workbench().check_part(id, &part)?;
            Ok(part)
        });
        let part = part.map_err(|error| format!("Nothing was created: {error}."))?;
        Ok(self.add_to_mission(id, space, owner_session, new.title, new.done_means, part))
    }

    pub fn add_to_mission(
        &mut self,
        id: ItemId,
        space: Space,
        session: Option<SessionId>,
        title: String,
        done_means: String,
        part: Part,
    ) -> (Act, String) {
        let number = self
            .add_item_for(id, space, session, title, done_means)
            .number;
        let mission = part.mission;
        if let Some(item) = self.ledger.edit::<Item>(id) {
            item.part = Some(part);
        }
        if let Some(mission) = self.ledger.edit::<Mission>(mission) {
            mission.stir();
        }
        (Act::Created(id), format!("This is item #{number}."))
    }

    /// Joins what has passed to the branches of the missions, for each one after the other,
    /// because each changes what the next is joined to.
    pub fn join_what_has_passed(&mut self) {
        let workbench = self.ledger.workbench();
        let is_busy = |member: &Member| self.worktrees.is_busy(member.session);
        let missions = workbench.missions.iter();
        let ready = missions.filter(|it| self.may_join(it) && !it.members.iter().any(is_busy));
        fn gate(item: &Item) -> Option<&Gate> {
            item.part.as_ref().map(|part| &part.gate)
        }
        let next = ready.map(|mission| {
            let mut parts = workbench.parts_of(mission.id).filter(|it| !it.is_closed());
            let passed = parts.find(|item| gate(item).is_some_and(Gate::is_passed));
            let mut open = workbench.judged_in(mission).filter(|it| !it.is_closed());
            let is_waiting = open.any(|item| gate(item).is_some_and(Gate::waits_for_mia));
            (mission.id, passed.map(|item| item.id), is_waiting)
        });
        for (mission, passed, is_waiting) in next.collect::<Vec<_>>() {
            let Some(item) = passed else {
                if !is_waiting {
                    self.forget_hurdle(mission);
                }
                continue;
            };
            match self.unjoined(item).map(|worker| worker.id) {
                Some(worker) => self.join(item, worker),
                None => self.finish_part(item),
            }
        }
    }

    /// Whether mia may do something now that ends on the branch of a mission. It does not while
    /// the user has yet to mend what keeps it from that.
    pub fn may_join(&self, mission: &Mission) -> bool {
        let due = self.joins_due.get(&mission.id);
        mission.is_at_work() && due.is_none_or(|due| *due <= self.now())
    }

    /// The work on an item has passed, and there is nothing left to be joined.
    fn finish_part(&mut self, id: ItemId) {
        let now = self.now();
        self.stirred = true;
        let Some(item) = self.ledger.edit::<Item>(id) else {
            return;
        };
        let _ = item.finish(0, now);
        let number = item.number;
        let mission = item.part.as_ref().map(|part| (part.mission, part.scope));
        let judged = item.part.as_mut().and_then(|part| {
            let by = part.gate.rounds().last().map(|round| round.by);
            // Should somebody open it again, that has to be judged, too.
            part.gate.begin_anew();
            by.filter(|_| {
                !part.gate.duties().is_empty() && matches!(part.scope, Scope::Work { .. })
            })
        });
        if let Some(worker) = judged {
            let what = format!(
                "#{number} is done. The judges have found nothing wrong with the work, and it is \
                 on the branch of the mission."
            );
            self.tell_lead(worker, Kind::Joined, what, Some(id));
        }
        if let Some((mission, Scope::Milestone)) = mission {
            self.milestone_has_passed(mission);
        }
        self.go_on_with_joined(id);
    }

    /// Whether something is on its way to the branch of a mission.
    fn is_joining(&self, mission: MissionId) -> bool {
        let mut parts = self.ledger.workbench().parts_of(mission);
        parts.any(|item| {
            let is_passed = item.part.as_ref().is_some_and(|part| part.gate.is_passed());
            let worker = self.unjoined(item.id).filter(|_| is_passed);
            worker.is_some_and(|worker| self.worktrees.is_busy(worker.id))
        })
    }

    /// Where a member has done its work, once nobody is at it any more.
    pub fn finished_work(&mut self, worker: SessionId) -> Option<Worktree> {
        match self.free_worktree(worker) {
            Ok(worktree) => Some(worktree),
            Err(Refused::Landing(hurdle @ Hurdle::NotTrusted)) => {
                self.wait_for_user(worker, hurdle);
                None
            }
            // Its program may still be on its way out.
            Err(_) => None,
        }
    }

    fn join(&mut self, item: ItemId, worker: SessionId) {
        let Some(worktree) = self.finished_work(worker) else {
            return;
        };
        let known = self.ledger.workbench().item(item);
        let message = known.map_or(String::new(), |item| item.title.clone());
        let judged = known.and_then(|item| item.part.as_ref()?.gate.work().cloned());
        let is_judged = judged.is_some();
        let place = worktree.clone();
        self.run_deed(
            [worker],
            false,
            move |git| {
                let join = || {
                    git.ensure(&place)?;
                    let look = git.changes(&place)?;
                    let changed: Vec<_> = look.files.iter().map(|file| file.path.clone()).collect();
                    let seen = &look.snapshot;
                    match &judged {
                        Some(judged) if judged.tree != seen.tree => Err(Error::Changed),
                        // What was judged, and not whatever has the same files.
                        Some(judged) => {
                            git.merge(&place, &judged.commit, &message).map(|_| changed)
                        }
                        None => git
                            .commit_and_merge(&place, seen, &message)
                            .map(|_| changed),
                    }
                };
                join().map_err(|error| git.cause(&place, error))
            },
            move |core, joined| match joined {
                Ok(changed) => core.is_joined(item, worker, worktree, changed),
                // It goes on with this when it starts again.
                Err(_) if core.quitting => {}
                Err(Error::Changed) if is_judged => core.judge_anew(item),
                Err(error) => core.is_not_joined(item, worker, &worktree, error),
            },
        );
    }

    /// All that a member has done is on the branch of the mission. Should there be more for it to
    /// do, it begins from there.
    fn is_joined(
        &mut self,
        item: ItemId,
        worker: SessionId,
        worktree: Worktree,
        changed: Vec<PathBuf>,
    ) {
        if let Some(part) = self
            .ledger
            .edit::<Item>(item)
            .and_then(|item| item.part.as_mut())
        {
            part.note_joined(worker, changed);
        }
        if let Ok(session) = self.existing(worker) {
            session.worktree = None;
        }
        self.clear_away(worker, worktree, |_| Ok(Loss::default()));
    }

    /// Something has kept the work of a member from being joined. What comes from the work itself
    /// is for the member to mend, and anything else for the user.
    pub fn is_not_joined(
        &mut self,
        item: ItemId,
        worker: SessionId,
        worktree: &Worktree,
        error: Error,
    ) {
        match error {
            Error::Conflicts(_) | Error::Changed | Error::Unfit(_) => {
                self.give_back(item, worker, not_joined(&error, worktree));
            }
            error => self.wait_for_user(worker, error.into()),
        }
    }

    /// Asks the user to mend what keeps the work of a member from being joined. mia looks by itself
    /// whether they have.
    pub fn wait_for_user(&mut self, member: SessionId, hurdle: Hurdle) {
        let now = self.now();
        let mission = self.ledger.workbench().mission_of(member).map(|it| it.id);
        if let Some(mission) = mission.and_then(|it| self.ledger.edit::<Mission>(it)) {
            mission.meet(hurdle, now);
            self.joins_due.insert(mission.id, now + TRY_AGAIN);
        }
    }

    /// Nothing waits any more for what the user was to mend.
    fn forget_hurdle(&mut self, id: MissionId) {
        let mission = self.ledger.workbench().mission(id);
        if mission.is_some_and(|mission| mission.standstill().is_some())
            && let Some(mission) = self.ledger.edit::<Mission>(id)
        {
            mission.pass_hurdle();
        }
    }

    /// The work of a member did not get through. Its job is open again, and it hears why.
    pub fn send_back_to_job(&mut self, worker: SessionId, why: String) {
        self.reopen_job(worker);
        let session = self.known(worker).ok();
        let (item, cause) = session.map_or((None, None), |it| (it.item(), it.cause));
        self.tell_member(worker, Kind::SentBack, why, item, cause);
    }

    /// Ends the mission that is led from here. The agent gets its answer once mia knows what is
    /// on the branch.
    pub fn end_mission(&mut self, lead: SessionId, reached: bool, answer: Responder<ToolResult>) {
        let id = match self.may_end(lead, reached) {
            Ok(mission) => mission,
            Err(why) => return self.answer_call(lead, Err(why), answer),
        };
        let ending = if reached {
            Ending::Reached
        } else {
            Ending::GivenUp
        };
        self.close_mission(id, ending, move |core, handed_in| {
            let told = match handed_in {
                Ok(ClosedMission::Merged { commit, target }) => {
                    let branch = target.as_deref().unwrap_or("the target branch");
                    let goal_done = core
                        .ledger
                        .workbench()
                        .mission(id)
                        .and_then(|m| core.ledger.workbench().item(m.terms.goal))
                        .map_or_else(String::new, |item| {
                            format!(" (#{} is now done)", item.number)
                        });
                    Ok(format!(
                        "The mission is over, and its changes are merged into `{branch}` as \
                         {commit}{goal_done}. Tell the user in a few sentences what has come of \
                         the mission."
                    ))
                }
                Ok(ClosedMission::Unmerged {
                    name,
                    hurdle: Some(hurdle),
                }) => Ok(format!(
                    "The mission is over, but Mia could not merge its branch automatically \
                     ({hurdle}). All that was joined waits under `{name}` for the user to look at."
                )),
                Ok(ClosedMission::Unmerged { name, hurdle: None }) => Ok(format!(
                    "The mission is over. What was joined so far stays on its branch under \
                     `{name}`."
                )),
                Ok(ClosedMission::NoChanges) => {
                    Ok("The mission is over. There is nothing on its branch.".into())
                }
                Err(why) => Err(format!("The mission goes on: {why}.")),
            };
            core.answer_call(lead, told.map(|told| (Act::Ended(id), told)), answer);
        });
    }

    fn may_end(&self, lead: SessionId, reached: bool) -> Result<MissionId, String> {
        let mission = self.led_mission(lead)?;
        let parts = self.ledger.workbench().parts_of(mission.id);
        let open = parts.filter(|item| !item.is_closed());
        let open: Vec<_> = open.map(|item| format!("#{}", item.number)).collect();
        if self.is_joining(mission.id) || self.worktrees.is_closing(mission.id) {
            return Err(
                "Nothing was ended, because Mia is just joining the work of a member. Try again \
                 in a moment."
                    .into(),
            );
        }
        if reached && !open.is_empty() {
            return Err(format!(
                "Nothing was ended, because this is still open: {}. Finish it or cancel it first.",
                open.join(", ")
            ));
        }
        Ok(mission.id)
    }

    /// Ends a mission once it is known what is on its branch; when `ending == Ending::Reached`,
    /// automatically commits and merges the mission branch into its target branch unless a git
    /// hurdle prevents merging.
    pub fn close_mission(
        &mut self,
        id: MissionId,
        ending: Ending,
        then: impl FnOnce(&mut Self, Result<ClosedMission, Hurdle>) + Send + 'static,
    ) {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission(id);
        let project = mission.and_then(|mission| workbench.project(mission.space.project?));
        let Some(mission) = mission.filter(|_| project.is_some_and(|it| it.trusted)) else {
            let ended = self.is_over_with(id, ending, BranchOutcome::NoChanges);
            return then(self, Ok(ended));
        };
        let worktree = mission.worktree.clone();
        let message = workbench
            .item(mission.terms.goal)
            .map_or_else(|| "Finish mission".into(), |item| item.title.clone());
        self.run_mission_close(
            id,
            move |git| close_branch(git, &worktree, ending, &message),
            move |core, closed| {
                let ended = match closed {
                    Err(hurdle) if ending == Ending::Reached => Err(hurdle),
                    Ok(outcome) => Ok(core.is_over_with(id, ending, outcome)),
                    Err(_) => Ok(core.is_over_with(id, ending, BranchOutcome::NoChanges)),
                };
                then(core, ended);
            },
        );
    }

    /// Nobody goes on, and what was joined is either merged (`Ending::Reached`) or left for the
    /// user when unmerged. If a script has led, the bot gets a report.
    fn is_over_with(
        &mut self,
        id: MissionId,
        ending: Ending,
        branch: BranchOutcome,
    ) -> ClosedMission {
        let now = self.now();
        self.stirred = true;
        let Some(mission) = self.ledger.edit::<Mission>(id) else {
            return ClosedMission::NoChanges;
        };
        if mission.is_over() {
            // Two have ended it at the same time.
            return ClosedMission::NoChanges;
        }
        mission.end(ending, now);
        let mission = mission.clone();
        self.renew_lead(&mission);
        self.forget_proposals(|proposal| proposal.id == id);
        let (reason, why) = match ending {
            Ending::Canceled => (
                NoReport::StoppedByUser,
                "The user has canceled the mission.",
            ),
            Ending::Reached | Ending::GivenUp => (NoReport::StoppedByBot, "The mission is over."),
        };
        for member in &mission.members {
            self.give_up(member.session, reason, why);
            self.end_program(member.session, false);
            if !self.programs.contains_key(&member.session) {
                self.tidy_up(member.session);
            }
        }
        let parts = self.ledger.workbench().parts_of(id);
        for item in parts.map(|item| item.id).collect::<Vec<_>>() {
            if let Some(item) = self.ledger.edit::<Item>(item)
                && !item.is_closed()
            {
                if let Some(part) = &mut item.part {
                    part.left_open = true;
                }
                let _ = item.cancel(0, now);
            }
        }
        let has_changes = !matches!(branch, BranchOutcome::NoChanges);
        let keeps_worktree = matches!(branch, BranchOutcome::Unmerged { .. });
        let report = mission.workflow.as_ref().map(|it| last_words(it, ending));
        if !has_changes && report.is_none() {
            return ClosedMission::NoChanges;
        }
        let (space, host, goal, owner_party) = (
            mission.space,
            mission.session,
            mission.terms.goal,
            mission.owner_party(),
        );
        let verdict = report.as_ref().map_or(Verdict::Succeeded, |it| it.0);
        let landing_record = match &branch {
            BranchOutcome::NoChanges => None,
            BranchOutcome::Merged {
                commit,
                extent,
                target,
            } => Some(Landing {
                state: LandingState::Decided(Fate::Merged),
                since: now,
                extent: extent.clone(),
                pull_request: None,
                merged_commit: Some(commit.clone()),
                target_branch: target.clone(),
                hurdle: None,
            }),
            BranchOutcome::Unmerged {
                extent,
                target,
                hurdle,
            } => Some(Landing {
                state: LandingState::Undecided,
                since: now,
                extent: extent.clone(),
                pull_request: None,
                merged_commit: None,
                target_branch: target.clone(),
                hurdle: hurdle.clone(),
            }),
        };
        let existing = mission
            .landing
            .filter(|landing| self.known(*landing).is_ok());
        let (landing_id, name) = match existing {
            Some(landing_id) => {
                let name = self
                    .known(landing_id)
                    .map_or_else(|_| String::new(), |session| session.title.clone());
                if let Ok(session) = self.existing(landing_id) {
                    session.verdict = Some(verdict);
                    session.worktree = keeps_worktree.then_some(mission.worktree);
                    if let Some(record) = landing_record {
                        session.landing = Some(record);
                    }
                }
                (landing_id, name)
            }
            None => {
                let Some(title) = self.ledger.workbench().item(goal).map(|i| i.title.clone())
                else {
                    return ClosedMission::NoChanges;
                };
                let Some(project) = space.project else {
                    return ClosedMission::NoChanges;
                };
                let Ok(base_worker) = self.new_worker(space, host, project, &title, Some(goal))
                else {
                    return ClosedMission::NoChanges;
                };
                let worker = Session {
                    verdict: Some(verdict),
                    worktree: keeps_worktree.then_some(mission.worktree),
                    landing: landing_record,
                    ..base_worker
                };
                let (landing_id, name) = (worker.id, worker.title.clone());
                self.ledger.add(worker);
                if let Some(mission) = self.ledger.edit::<Mission>(id) {
                    mission.landing = Some(landing_id);
                }
                (landing_id, name)
            }
        };
        if matches!(branch, BranchOutcome::Merged { .. })
            && let Some(goal_item) = self.ledger.edit::<Item>(goal)
        {
            let _ = goal_item.finish(0, now);
        }
        if let Some((verdict, text)) = report {
            let _ = self.post(
                landing_id,
                owner_party,
                Kind::Report(verdict),
                text,
                Some(goal),
            );
        }
        if keeps_worktree {
            self.tidy_up(landing_id);
        }
        match branch {
            BranchOutcome::NoChanges => ClosedMission::NoChanges,
            BranchOutcome::Merged { commit, target, .. } => {
                ClosedMission::Merged { commit, target }
            }
            BranchOutcome::Unmerged { hurdle, .. } => ClosedMission::Unmerged { name, hurdle },
        }
    }

    /// The mission in which whoever leads it from this session has to be woken, because everybody
    /// is silent and nothing is to come by itself.
    pub fn silent_mission(&self, lead: &Session) -> Option<MissionId> {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission_led_from(lead)?;
        if !mission.is_at_work() || lead.is_worker() && !lead.has_open_job() {
            return None;
        }
        let is_at_rest = matches!(
            lead.state,
            SessionState::Stopped { interrupted: false }
                | SessionState::Idle(None | Some(Outcome::Completed))
        );
        if !is_at_rest || self.receiver(lead).is_typed_to() {
            return None;
        }
        let is_member = |party| matches!(party, Party::Worker(it) if mission.member(it).is_some());
        let mut members = mission
            .members
            .iter()
            .filter_map(|member| workbench.session(member.session));
        let mut items = workbench.items.iter().filter(|item| {
            item.id == mission.terms.goal
                || item
                    .part
                    .as_ref()
                    .is_some_and(|part| part.mission == mission.id)
                || item.asker == Some(lead.id)
        });
        let mut messages = workbench.messages.iter();
        let mut questions = workbench.open_questions().into_iter();
        let is_anything_to_come = members
            .any(|it| it.id != lead.id && it.has_open_job() && !self.has_others_before(it))
            || items.any(|item| {
                let part = item.part.as_ref();
                let goes_on = part.is_some_and(|part| part.gate.waits_for_mia());
                goes_on && !item.is_closed() || matches!(item.state(), ItemState::NeedsYou(_))
            })
            || messages.any(|message| {
                message.kind.wakes()
                    && !matches!(message.delivery, Delivery::Delivered | Delivery::Canceled)
                    && (is_member(message.from) || is_member(message.to))
            })
            || questions.any(|question| workbench.receives(lead, question.from))
            || self.worktrees.is_busy_in(mission)
            || !lead.page_requests.open().is_empty();
        (!is_anything_to_come).then_some(mission.id)
    }

    /// Wakes whoever leads a mission in which everybody is silent. If that has not helped the last
    /// time, the user is asked.
    pub fn rouse(&mut self, lead: SessionId, mission: MissionId) {
        let now = self.now();
        let mission = self.ledger.edit::<Mission>(mission);
        if !mission.is_some_and(|mission| mission.fall_silent(now)) {
            self.stirred = true;
        } else if self.programs.contains_key(&lead) {
            self.send_nudge(lead, Nudge::Silence);
        } else {
            self.start_program(lead, Some(Nudge::Silence));
        }
    }

    pub fn describe_mission(&self, mission: &Mission) -> String {
        let goal = self.ledger.workbench().item(mission.terms.goal);
        let goal = goal.map_or(String::new(), |goal| {
            format!("#{} {}: ", goal.number, goal.title)
        });
        let state: &str = match (mission.state(), mission.standstill()) {
            (_, Some(Standstill::Hurdle { hurdle, .. })) => &format!(
                "at work, but nothing can be joined until the user has mended this: {hurdle}. Mia \
                 has asked them and tries again by itself"
            ),
            (_, Some(Standstill::Script(error))) => &format!(
                "stopped until the user lets it go on, because its script cannot ({error})"
            ),
            (MissionState::AtWork, _) => "at work",
            (MissionState::Stopped(_), _) => "stopped until the user lets it go on",
            (MissionState::Over(_), _) => "over",
        };
        let duties: Vec<_> = Duty::of_members(&mission.terms.duties).collect();
        let duties: Vec<_> = duties
            .iter()
            .map(|it| it.name(&mission.terms.duties))
            .collect();
        let brief = mission.terms.brief.as_ref();
        let brief = brief.map(|brief| describe_brief(brief).trim_end().replace('\n', "\n  "));
        let brief = brief.map_or(String::new(), |brief| format!(". {brief}"));
        let turns = match mission.terms.limits.turns {
            Some(limit) => format!("after {} of {limit} turns", mission.used().turns),
            None => format!("after {} turns", mission.used().turns),
        };
        format!(
            "{goal}{state}, in the formation `{}`, on the branch `{}`, {turns}. Its \
             members can have these duties: {}{brief}",
            mission.terms.formation.name(),
            mission.worktree.branch,
            duties.join(", ")
        )
    }

    /// What a worker is there for in its mission, to be added to what else is said about it.
    pub fn duty_of(&self, worker: &Session) -> Option<String> {
        let mission = self.ledger.workbench().mission_of(worker.id)?;
        let duty = &mission.member(worker.id)?.duty;
        Some(format!(", there to {}", duty.name(&mission.terms.duties)))
    }

    /// What an item is in its mission, to be added to what else is said about it.
    pub fn describe_part(&self, item: &Item) -> String {
        let Some(part) = &item.part else {
            return String::new();
        };
        let mut text = self.describe_gate(part);
        let before = self.ledger.workbench().still_before(item);
        let before: Vec<_> = before.map(|item| format!("#{}", item.number)).collect();
        if !before.is_empty() {
            text += &format!(", comes after {}", before.join(", "));
        }
        let owns: Vec<_> = part
            .owns()
            .iter()
            .map(|it| format!("`{}`", it.display()))
            .collect();
        if !owns.is_empty() {
            text += &format!(", owns {}", owns.join(", "));
        }
        text
    }

    /// What a member has to know of its mission.
    pub fn membership(&self, session: &Session) -> Option<Membership> {
        let workbench = self.ledger.workbench();
        let mission = workbench.mission_of(session.id)?;
        let part = session.item().and_then(|item| workbench.item(item));
        let others = workbench.parts_of(mission.id);
        let others = others.filter(|item| !item.is_closed() && Some(item.id) != session.item());
        let superior = workbench.superior(session)?;
        let member = mission.member(session.id)?;
        let bot = member.appointment.bot.and_then(|bot| workbench.bot(bot));
        Some(Membership {
            member: session.title.clone(),
            bot: bot.map(|bot| bot.name.clone()),
            duty: member.duty.clone(),
            lead: mission
                .lead()
                .map(|lead| self.name_of(Party::Worker(lead.session))),
            superior: self.name_of(superior),
            goal: workbench.item(mission.terms.goal)?.clone(),
            part: part.cloned(),
            others: others.cloned().collect(),
            mission: mission.clone(),
        })
    }
}

/// Inspects a closing mission's branch, auto-merging it into its target branch when
/// `ending == Ending::Reached` unless a git hurdle (such as conflicts or dirty target checkout)
/// keeps it from merging cleanly.
fn close_branch(
    git: &Git,
    worktree: &Worktree,
    ending: Ending,
    message: &str,
) -> Result<BranchOutcome, Hurdle> {
    let lock = crate::worktrees::repo_merge_lock(&worktree.repository);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    git.ensure_branch(worktree)
        .map_err(|e| Hurdle::from(git.cause(worktree, e)))?;
    git.ensure(worktree)
        .map_err(|e| Hurdle::from(git.cause(worktree, e)))?;
    let look = git
        .changes(worktree)
        .map_err(|e| Hurdle::from(git.cause(worktree, e)))?;
    if look.files.is_empty() {
        let _ = git.remove(worktree, &Loss::default());
        return Ok(BranchOutcome::NoChanges);
    }
    let extent = look.changes.extent();
    let target = worktree.target.clone();
    if ending == Ending::Reached {
        match git.commit_and_merge(worktree, &look.snapshot, message) {
            Ok(commit) => {
                let _ = git.remove(worktree, &Loss::default());
                Ok(BranchOutcome::Merged {
                    commit,
                    extent,
                    target,
                })
            }
            Err(error) => {
                let extent = git
                    .changes(worktree)
                    .map(|l| l.changes.extent())
                    .unwrap_or(extent);
                let hurdle = Hurdle::from(git.cause(worktree, error));
                Ok(BranchOutcome::Unmerged {
                    extent,
                    target,
                    hurdle: Some(hurdle),
                })
            }
        }
    } else {
        Ok(BranchOutcome::Unmerged {
            extent,
            target,
            hurdle: None,
        })
    }
}

/// The duty that an agent or a script calls by this name.
pub fn find_duty(terms: &Terms, name: &str) -> Option<Duty> {
    let mut duties = Duty::of_members(&terms.duties);
    duties.find(|duty| is_same_name(duty.name(&terms.duties), name))
}

fn duty_named(mission: &Mission, name: &str) -> Result<Duty, String> {
    let terms = &mission.terms;
    find_duty(terms, name).ok_or_else(|| {
        let names = Duty::of_members(&terms.duties);
        let names: Vec<_> = names.map(|duty| duty.name(&terms.duties)).collect();
        format!(
            "Nothing was done: there is no duty `{name}`, only: {}.",
            names.join(", ")
        )
    })
}

/// Why the work of a member could not be joined, and what it is to do about it.
fn not_joined(error: &Error, worktree: &Worktree) -> String {
    let branch = worktree.target.as_deref().unwrap_or_default();
    match error {
        Error::Conflicts(files) => {
            let files: Vec<_> = files
                .iter()
                .map(|it| format!("- {}", it.display()))
                .collect();
            format!(
                "Your work cannot be joined to `{branch}`, the branch of the mission: others have \
                 changed the same places meanwhile, in\n\n{}\n\nMerge that branch into yours, \
                 keep what both sides need, check your work once more, commit it, and report \
                 again. What the others have done has been accepted, so do not undo it.",
                files.join("\n")
            )
        }
        error => format!(
            "Mia could not join your work to `{branch}`, the branch of the mission: {error}. See \
             to what is in the way in your worktree, and report again."
        ),
    }
}
