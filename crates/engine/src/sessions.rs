//! What the user does with sessions, and what sessions do next.

use std::{collections::HashMap, mem};

use jiff::Timestamp;
use mia_domain::{
    AgentId, AgentSettings, Approval, ChainId, Effect, InputId, Limits, MailStep, MessageId,
    MissionId, Mode, NewSession, NoReport, Nudge, Obstacle, Outcome, PermissionMode, Refused,
    Response, Role, Run, Session, SessionCommand, SessionId, SessionState, Signal, Subject, Words,
};

use crate::{
    core::{Core, new_id},
    mail::Waiting,
    programs::Program,
};

/// Something that a session could do next.
struct Next {
    session: SessionId,
    step: Step,
    /// What begins by itself waits until fewer sessions are at work. What the user has asked for
    /// does not wait.
    since: Option<Timestamp>,
}

enum Step {
    Start,
    Prompt(InputId),
    Run(Run),
    Mail(Vec<MessageId>),
    Nudge(Nudge),
    /// Whoever leads a mission hears that everybody in it is silent.
    Rouse(MissionId),
    /// The worker will not report any more.
    GiveUp,
    End {
        restart: bool,
    },
}

impl Core {
    pub fn session_command(&mut self, command: SessionCommand) -> Result<(), Refused> {
        use SessionCommand::*;
        self.stirred = true;
        match command {
            Start(new) => self.start_session(new),
            Say {
                session,
                words,
                steer,
            } => self.say(session, words, steer),
            SendNow { session, prompt } => {
                if !self.existing(session)?.queue.put_first(prompt) {
                    return Err(Refused::Gone);
                }
                self.try_again(session);
                self.steer(session, prompt);
                Ok(())
            }
            TakeBack { session, prompt } => {
                let taken = self.existing(session)?.queue.remove(prompt);
                taken.then_some(()).ok_or(Refused::Gone)
            }
            Interrupt(session) => self.interrupt(session),
            Stop(session) => {
                self.known(session)?;
                self.drop_runs(session);
                self.give_up(session, NoReport::StoppedByUser, "The user stopped it.");
                self.end_program(session, false);
                Ok(())
            }
            Resume(session) => self.resume(session),
            BeginAnew(session) => {
                self.require_active_bot(session)?;
                self.require_free(session)?;
                if self.programs.contains_key(&session) {
                    return Err(Refused::AtWork);
                }
                self.existing(session)?.native_id = None;
                self.start_program(session, None);
                Ok(())
            }
            SwitchMode { session, mode } => self.switch_mode(session, mode),
            Answer {
                session,
                inquiry,
                response,
            } => {
                self.known(session)?;
                let connection = self.connection(session).ok_or(Refused::Gone)?;
                self.after_saving(move || connection.answer(&inquiry, response));
                Ok(())
            }
            Permit {
                session,
                permit,
                allowed,
            } => self.permit(session, &permit, allowed),
            HandBack { session, page } => self.hand_back(session, page),
            Change {
                session,
                selection,
                permission,
            } => {
                let known = self.known(session)?;
                self.check_permission(&known.agent.agent, known.mode, permission)?;
                let changed = self.existing(session)?;
                changed.agent.selection = selection;
                let before = mem::replace(&mut changed.permission, permission);
                self.apply_settings(session);
                if before != permission {
                    self.allow_what_is_asked(session);
                    self.pass_on_permission(session);
                }
                Ok(())
            }
            Rename { session, title } => {
                let known = self.existing(session)?;
                if known.is_worker() {
                    return Err(Refused::NameInUse);
                }
                known.rename(&title).then_some(()).ok_or(Refused::Empty)
            }
            Archive { session, archived } => self.archive(session, archived),
            Delete(session) => {
                let (role, archived, from_template, can_delete) = {
                    let workbench = self.ledger.workbench();
                    let known = workbench.session(session).ok_or(Refused::Gone)?;
                    (
                        known.role,
                        known.archived,
                        known.template.is_some(),
                        workbench.can_delete_session(session),
                    )
                };
                self.require_free(session)?;
                if !can_delete {
                    return Err(Refused::InMission);
                }
                self.delete_session(session);
                match role {
                    // A manually joined bot keeps at least one Home in its space if none remains.
                    Role::Home(space)
                        if !archived
                            && !from_template
                            && self.ledger.workbench().home(space).is_none() =>
                    {
                        self.home(space).map(drop)
                    }
                    _ => {
                        if let Some(space) = role.space().filter(|sp| sp.project.is_some())
                            && self.ledger.workbench().is_bot_orphaned(space.bot)
                        {
                            let _ = self.delete_bot(space.bot);
                        }
                        Ok(())
                    }
                }
            }
        }
    }

    fn start_session(&mut self, new: NewSession) -> Result<(), Refused> {
        let project = self.ledger.workbench().project(new.project);
        if project.ok_or(Refused::Gone)?.folder().is_none() {
            return Err(Obstacle::NotTrusted.into());
        }
        let mode = self.mode(&new.agent.agent, new.mode)?;
        self.check_permission(&new.agent.agent, mode, new.permission)?;
        let session = Session {
            project: Some(new.project),
            mode,
            permission: new.permission,
            ..Session::new(new.id, Role::Direct, new.agent, self.now())
        };
        self.ledger.add(session);
        self.start_program(new.id, None);
        Ok(())
    }

    /// The user speaks in a session.
    pub fn say(&mut self, id: SessionId, words: Words, steer: bool) -> Result<(), Refused> {
        if words.is_empty() {
            return Err(Refused::Empty);
        }
        self.require_active_bot(id)?;
        if self
            .known(id)
            .is_ok_and(|s| s.is_worker() && s.verdict.is_some())
        {
            self.escalated_landings.insert(id);
        }
        let prompt = self.add_prompt(id, words, None)?;
        if self.known(id)?.archived {
            self.existing(id)?.archived = false;
        }
        if steer {
            self.steer(id, prompt);
        }
        Ok(())
    }

    /// Puts the user's words into the queue of a session, which gets their pictures. They may be
    /// said in a chain.
    pub fn add_prompt(
        &mut self,
        id: SessionId,
        words: Words,
        chain: Option<ChainId>,
    ) -> Result<InputId, Refused> {
        self.take_pictures(id, &words)?;
        let prompt = new_id();
        let session = self.existing(id)?;
        if words.for_shell().is_none() {
            session.name_after(&words.text);
        }
        session.queue.add(prompt, words, chain);
        self.try_again(id);
        self.stirred = true;
        Ok(prompt)
    }

    /// Gives the agent a prompt at once, in the middle of its turn or although it has reached a
    /// limit. An agent that is ready gets it anyway.
    fn steer(&mut self, id: SessionId, prompt: InputId) {
        let now = self.now();
        let session = self.ledger.workbench().session(id);
        if session.is_some_and(|session| {
            let mut prompts = session.queue.prompts().iter();
            let prompt = prompts.find(|it| it.id == prompt);
            // An agent does not run a command in the middle of a turn, and may end that for it.
            let is_command = prompt.is_some_and(|it| it.words.is_command());
            is_in_turn(&session.state) && !is_command || session.state.waits_until(now).is_some()
        }) {
            self.send_prompt(id, prompt);
        }
    }

    /// What kept the agent from starting may be gone, now that the user wants something of it.
    pub fn try_again(&mut self, id: SessionId) {
        let now = self.now();
        if let Ok(session) = self.existing(id)
            && matches!(session.state, SessionState::CannotStart(_))
        {
            session.hear(Signal::Exited, now);
        }
    }

    pub fn interrupt(&mut self, id: SessionId) -> Result<(), Refused> {
        let is_in_turn = is_in_turn(&self.known(id)?.state);
        if is_in_turn && let Some(connection) = self.connection(id) {
            self.after_saving(move || connection.interrupt());
        } else if let Some(program) = self.programs.get_mut(&id)
            && program.is_sent_something()
        {
            program.interrupt_soon = true;
        } else {
            // The turn has not come as far as the agent.
            self.existing(id)?.queue.turn_ended(&Outcome::Interrupted);
            self.drop_runs(id);
        }
        Ok(())
    }

    /// Starts the program of a session, or again if it is just ending.
    pub fn resume(&mut self, id: SessionId) -> Result<(), Refused> {
        self.require_active_bot(id)?;
        if let Some(is_ending) = self.programs.get(&id).map(Program::is_ending) {
            if self.known(id)?.archived {
                self.existing(id)?.archived = false;
            }
            if is_ending {
                self.end_program(id, true);
            }
            return Ok(());
        }
        self.require_free(id)?;
        if self.known(id)?.archived {
            self.existing(id)?.archived = false;
        }
        let session = self.known(id)?;
        let (was_cut_off, has_conversation, queue_is_empty) = (
            session.state == SessionState::Stopped { interrupted: true },
            session.native_id.is_some(),
            session.queue.is_empty(),
        );
        let chain = session.cause.map(|cause| cause.chain);
        let mission = self
            .ledger
            .workbench()
            .mission_led_from(session)
            .or_else(|| self.ledger.workbench().mission_of(id))
            .map(|mission| mission.id);
        if let Some(mission) = mission.and_then(|it| self.ledger.edit::<mia_domain::Mission>(it)) {
            mission.stir();
        }
        // Without a conversation the new program knows nothing of the turn that was cut off.
        if was_cut_off
            && !has_conversation
            && let Ok(page) = self.page(id, None, 100)
        {
            let mut prompt = None;
            for event in page.events {
                match event.entry {
                    mia_domain::Entry::Messages(messages) => {
                        for message in messages {
                            if let Some(message) = self.ledger.edit::<mia_domain::Message>(message)
                                && message.delivery == mia_domain::Delivery::Delivered
                            {
                                message.delivery = mia_domain::Delivery::Waiting;
                            }
                        }
                    }
                    mia_domain::Entry::User(words) => prompt = Some(words),
                    _ => {}
                }
            }
            if queue_is_empty && let Some(words) = prompt {
                let _ = self.add_prompt(id, words, chain);
            }
        }
        let nudge = (was_cut_off && has_conversation).then_some(Nudge::GoOn);
        self.start_program(id, nudge);
        Ok(())
    }

    fn switch_mode(&mut self, id: SessionId, mode: Mode) -> Result<(), Refused> {
        let session = self.known(id)?;
        if session.mode == mode {
            return Ok(());
        }
        self.mode(&session.agent.agent, Some(mode))?;
        let program = self.programs.get(&id);
        if session.state.is_running() || program.is_some_and(|it| !can_be_sent_something(it)) {
            return Err(Refused::AtWork);
        }
        self.existing(id)?.mode = mode;
        self.end_program(id, true);
        Ok(())
    }

    fn archive(&mut self, id: SessionId, archived: bool) -> Result<(), Refused> {
        let (already, manageable) = {
            let workbench = self.ledger.workbench();
            let known = workbench.session(id).ok_or(Refused::Gone)?;
            (known.archived, workbench.is_session_manageable(id))
        };
        self.require_free(id)?;
        if !manageable {
            return Err(Refused::InMission);
        }
        if already == archived {
            return Ok(());
        }
        if archived {
            self.drop_runs(id);
            self.give_up(id, NoReport::StoppedByUser, "The user archived it.");
            self.forget_proposals(|proposal| proposal.session == id);
            self.end_program(id, false);
            let memory = self.memory.clone();
            let now = self.now();
            self.in_background(
                move || {
                    let _ = memory.schedule_session_purge(id, now);
                },
                |_, ()| {},
            );
        }
        self.existing(id)?.archived = archived;
        Ok(())
    }

    pub fn delete_session(&mut self, id: SessionId) {
        self.escalated_landings.remove(&id);
        self.drop_runs(id);
        self.give_up(id, NoReport::StoppedByUser, "The user deleted it.");
        self.forget_proposals(|proposal| proposal.session == id);
        self.lose_work(id);
        let session = self.ledger.workbench().session(id);
        let worktree = session.and_then(|session| self.trusted_worktree(session));
        self.ledger.delete_session(id);
        {
            let memory = self.memory.clone();
            let now = self.now();
            self.in_background(
                move || {
                    let _ = memory.purge_session(id, now);
                },
                |_, ()| {},
            );
        }
        if let Some(worktree) = worktree {
            self.retire_deleted_worktree(id, worktree);
        }
        if self.programs.contains_key(&id) {
            self.end_program(id, false);
        } else {
            self.forget(id);
        }
    }

    pub fn known(&self, id: SessionId) -> Result<&Session, Refused> {
        self.ledger.workbench().session(id).ok_or(Refused::Gone)
    }

    /// The record of a session, to be changed.
    pub fn existing(&mut self, id: SessionId) -> Result<&mut Session, Refused> {
        self.ledger.edit(id).ok_or(Refused::Gone)
    }

    pub fn require_active_bot(&self, id: SessionId) -> Result<(), Refused> {
        let workbench = self.ledger.workbench();
        match workbench.session(id).and_then(Session::space) {
            Some(space) if workbench.is_paused(space) => Err(Refused::BotPaused),
            _ => Ok(()),
        }
    }

    /// Nothing may begin in a worktree that is just being changed or removed.
    fn require_free(&self, id: SessionId) -> Result<(), Refused> {
        let is_free = !self.worktrees.is_busy(id);
        is_free.then_some(()).ok_or(Refused::AtWork)
    }

    pub fn is_blocked(&self, agent: &AgentId) -> bool {
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        settings.is_blocked(agent)
    }

    /// Agents that the user has blocked finish what they are doing, and are not started again.
    pub fn let_the_blocked_end(&mut self) {
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        let workbench = self.ledger.workbench();
        for (id, program) in &mut self.programs {
            let session = workbench.session(*id);
            program.outdated |= session.is_some_and(|it| settings.is_blocked(&it.agent.agent));
        }
    }

    /// The mode for a session with this agent: the one that is `wanted`, or else the one chosen
    /// for the agent, or else the only one it has.
    pub fn mode(&self, agent: &AgentId, wanted: Option<Mode>) -> Result<Mode, Obstacle> {
        let (_, profile) = self
            .agent(agent)
            .ok_or_else(|| Obstacle::UnknownAgent(agent.0.clone()))?;
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        let mode = profile.mode(wanted, settings.mode(agent));
        mode.ok_or(Obstacle::NoSuchMode)
    }

    /// Whoever may do everything has nothing left to ask, also of what it has asked before.
    pub fn allow_what_is_asked(&mut self, session: SessionId) {
        let known = self.ledger.workbench().session(session);
        if known.is_none_or(|it| it.permission != PermissionMode::FullAccess) {
            return;
        }
        let Some(connection) = self.connection(session) else {
            return;
        };
        let live = self.lives.get(&session);
        let asked = live.into_iter().flat_map(|live| &live.inquiries);
        let answers: Vec<_> = asked
            .filter_map(|inquiry| match &inquiry.subject {
                Subject::Tool { approvals, .. } => {
                    let allows = |it: &&Approval| it.effect == Effect::AllowOnce;
                    let once = approvals.iter().find(allows)?;
                    Some((inquiry.id.clone(), Response::Approval(once.id.clone())))
                }
                Subject::Decisions(_) | Subject::Elsewhere { .. } => None,
            })
            .collect();
        self.after_saving(move || {
            for (inquiry, response) in answers {
                connection.answer(&inquiry, response);
            }
        });
    }

    pub fn check_permission(
        &self,
        agent: &AgentId,
        mode: Mode,
        permission: PermissionMode,
    ) -> Result<(), Refused> {
        let profile = self.agent(agent).map(|(_, profile)| profile);
        let capabilities = profile.as_ref().and_then(|it| it.capabilities(mode));
        let has = capabilities
            .is_some_and(|it| it.permissions.is_empty() || it.permissions.contains(&permission));
        has.then_some(()).ok_or(Refused::NoSuchPermission)
    }

    /// Lets every session do what it can do next.
    pub fn go_on(&mut self) {
        if self.quitting {
            return;
        }
        self.see_to_leads();
        self.mind_the_mail();
        self.see_to_gates();
        self.join_what_has_passed();
        self.follow_scripts();
        self.begin_what_can();
        self.ask_about_changes();
    }

    fn begin_what_can(&mut self) {
        let workbench = self.ledger.workbench();
        let mail = self.waiting_mail();
        let sessions = workbench.sessions.iter();
        let next = sessions
            .filter(|session| {
                !session.archived
                    && session
                        .space()
                        .is_none_or(|space| !workbench.is_paused(space))
            })
            .filter_map(|session| self.next(session, &mail));
        let (at_once, mut waiting): (Vec<_>, Vec<_>) = next.partition(|it| it.since.is_none());
        for next in at_once {
            self.carry_on(next);
        }
        let limit = self.setting::<Limits>(Limits::NAME).sessions;
        while limit.is_none_or(|limit| self.sessions_at_work() < limit)
            && let Some(next) = self.take_turn(&mut waiting)
        {
            self.carry_on(next);
        }
    }

    /// Whoever has waited longest in the project whose turn it is. Projects take turns, so that
    /// one with much to do leaves places to the others.
    fn take_turn(&mut self, waiting: &mut Vec<Next>) -> Option<Next> {
        let project = |next: &Next| self.known(next.session).ok()?.project;
        let turn = |next: &Next| {
            let last = self.turns.iter().position(|it| *it == project(next));
            (last, next.since)
        };
        let waiting_now = waiting.iter().enumerate();
        let with_place = waiting_now.filter(|(_, next)| self.has_place(next.session));
        let (nth, _) = with_place.min_by_key(|(_, it)| turn(it))?;
        let next = waiting.remove(nth);
        let project = project(&next);
        self.turns.retain(|it| *it != project);
        self.turns.push(project);
        Some(next)
    }

    fn carry_on(&mut self, next: Next) {
        let Next {
            session,
            step,
            since,
        } = next;
        match step {
            Step::Start => {
                self.begin_with_item(session);
                self.start_program(session, None);
                // One that comes back only for a question leaves again after the answer.
                let is_over = |it: &Session| it.is_worker() && !it.has_open_job();
                if since.is_some()
                    && self.known(session).is_ok_and(is_over)
                    && let Some(program) = self.programs.get_mut(&session)
                {
                    program.is_done = true;
                }
            }
            Step::Prompt(prompt) => self.send_prompt(session, prompt),
            Step::Run(run) => self.send_run(session, run),
            Step::Mail(messages) => self.deliver(session, messages),
            Step::Nudge(nudge) => self.send_nudge(session, nudge),
            Step::GiveUp => {
                let why = "Mia asked it for the report, and it ended its turn without one.";
                self.give_up(session, NoReport::Withheld, why);
                self.end_program(session, false);
            }
            Step::Rouse(mission) => self.rouse(session, mission),
            Step::End { restart } => self.end_program(session, restart),
        }
    }

    /// What a session can do now, if anything.
    fn next(&self, session: &Session, mail: &HashMap<SessionId, Waiting>) -> Option<Next> {
        let id = session.id;
        let at_once = |step| {
            Some(Next {
                session: id,
                step,
                since: None,
            })
        };
        let program = self.programs.get(&id);
        let is_free = match (&session.state, program) {
            (SessionState::Stopped { .. }, None) => true,
            (SessionState::Idle(_), Some(program)) => {
                can_be_sent_something(program) && !session.is_at_limit(self.now())
            }
            _ => false,
        };
        if !is_free || self.worktrees.is_busy(id) {
            return None;
        }
        if let Some(program) = program {
            // Starting again would cost the user what they have half-typed there.
            if program.outdated && !program.has_draft() {
                let restart = !self.is_blocked(&session.agent.agent);
                return at_once(Step::End { restart });
            }
            if let Some(nudge) = &program.nudge {
                return at_once(Step::Nudge(nudge.clone()));
            }
        }
        let news = session.page_requests.news();
        if !news.is_empty() {
            return at_once(match program {
                Some(_) => Step::Nudge(Nudge::Pages(news.to_vec())),
                None => Step::Start,
            });
        }
        if let Some(prompt) = session.queue.next() {
            return at_once(match program {
                Some(_) => Step::Prompt(prompt),
                None => Step::Start,
            });
        }
        if program.is_some_and(|it| !it.knows_it_is_full) && self.should_hand_over(session) {
            return at_once(Step::Nudge(Nudge::ContextFull));
        }
        let is_held = self.is_held(session);
        if let Some(run) = self.waiting_run(id)
            && !self.receiver(session).is_typed_to()
        {
            return Some(Next {
                session: id,
                step: match program {
                    Some(_) => Step::Run(run.clone()),
                    None => Step::Start,
                },
                since: Some(run.at),
            });
        }
        if !is_held && let Some(mail) = mail.get(&id) {
            let step = match self.next_mail_step(session, mail) {
                MailStep::Deliver => Some(Step::Mail(mail.messages.clone())),
                MailStep::Resume => Some(Step::Start),
                MailStep::Hold(_) => None,
            };
            if let Some(step) = step {
                return Some(Next {
                    session: id,
                    step,
                    since: mail.since,
                });
            }
        }
        if let Some(mission) = self.silent_mission(session) {
            return at_once(Step::Rouse(mission));
        }
        // Nobody has anything for the agent. It may still owe something itself.
        let program = program?;
        let leads = self.ledger.workbench().mission_led_from(session).is_some();
        if !is_held
            && !self.receiver(session).is_typed_to()
            && (session.has_open_job() || leads)
            && let SessionState::Idle(Some(Outcome::Failed {
                retry_at: Some(until),
                ..
            })) = session.state
            && until <= self.now()
        {
            return Some(Next {
                session: id,
                step: Step::Nudge(Nudge::GoOn),
                since: Some(until),
            });
        }
        let has_ended_its_turn =
            !is_held && session.state == SessionState::Idle(Some(Outcome::Completed));
        if has_ended_its_turn
            && !self.receiver(session).is_typed_to()
            && let Some(question) = self.forgotten_question(session, &program.questions)
        {
            return at_once(Step::Nudge(Nudge::ReplyMissing(question)));
        }
        if program.is_done {
            return at_once(Step::End { restart: false });
        }
        if !session.has_open_job()
            || !has_ended_its_turn
            || leads
            || self.is_awaiting_something(session)
        {
            None
        } else if program.is_reminded {
            at_once(Step::GiveUp)
        } else {
            at_once(Step::Nudge(Nudge::ReportMissing))
        }
    }

    /// Whoever has work to finish for others tries again by itself when a turn has failed, so
    /// that one hiccup does not stop everybody.
    pub fn let_it_try_again(&mut self, id: SessionId) {
        let now = self.now();
        let workbench = self.ledger.workbench();
        let has_work = workbench
            .session(id)
            .is_some_and(|it| it.has_open_job() || workbench.mission_led_from(it).is_some());
        if has_work && let Some(session) = self.ledger.edit::<Session>(id) {
            session.try_again(now);
        }
    }

    /// Whether a session is in a turn, or was given something to begin one with.
    pub fn is_in_turn_soon(&self, id: SessionId) -> bool {
        let program = self.programs.get(&id);
        program.is_some_and(Program::is_sent_something)
            || self
                .known(id)
                .is_ok_and(|session| is_in_turn(&session.state))
    }

    /// Whether a session is in a turn, or about to begin one.
    pub fn is_at_work(&self, id: SessionId) -> bool {
        self.programs.get(&id).is_some_and(|program| {
            program.is_starting()
                || program.is_sent_something()
                || self
                    .known(id)
                    .is_ok_and(|session| session.state.is_running())
        })
    }

    fn sessions_at_work(&self) -> usize {
        self.programs
            .keys()
            .filter(|id| self.is_at_work(**id))
            .count()
    }
}

/// Whether the agent is in the middle of a turn, as far as mia knows.
pub fn is_in_turn(state: &SessionState) -> bool {
    let has_none = matches!(state, SessionState::Starting | SessionState::Unresponsive);
    state.is_running() && !has_none
}

fn can_be_sent_something(program: &Program) -> bool {
    program.is_open() && !program.is_sent_something()
}
