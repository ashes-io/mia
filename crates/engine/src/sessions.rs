//! What the user does with sessions, and what sessions do next.

use std::collections::HashSet;

use mia_domain::{
    AgentId, AgentSettings, BotId, InputId, Limits, Mode, NewSession, Nudge, Obstacle, Outcome,
    PermissionMode, Refused, Role, Session, SessionCommand, SessionId, SessionState, Signal,
};

use crate::{
    core::{Core, new_id},
    programs::Program,
};

/// Something that a session could do next.
struct Next {
    session: SessionId,
    step: Step,
    /// The user has asked for it, so it does not wait for other sessions to finish.
    by_user: bool,
}

enum Step {
    Start,
    Prompt(InputId),
    Nudge(Nudge),
    Restart,
}

impl Core {
    pub fn session_command(&mut self, command: SessionCommand) -> Result<(), Refused> {
        use SessionCommand::*;
        self.stirred = true;
        match command {
            Start(new) => self.start_session(new),
            Say {
                session,
                text,
                steer,
            } => self.say(session, text, steer),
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
                self.end_program(session, false);
                Ok(())
            }
            Resume(session) => self.resume(session),
            BeginAnew(session) => {
                self.require_active_bot(session)?;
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
            Change {
                session,
                selection,
                permission,
            } => {
                let known = self.known(session)?;
                self.check_permission(&known.agent.agent, known.mode, permission)?;
                let changed = self.existing(session)?;
                changed.agent.selection = selection;
                changed.permission = permission;
                self.apply_settings(session);
                Ok(())
            }
            Delete(session) => {
                self.known(session)?;
                self.delete_session(session);
                Ok(())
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
    pub fn say(&mut self, id: SessionId, text: String, steer: bool) -> Result<(), Refused> {
        if text.trim().is_empty() {
            return Err(Refused::Empty);
        }
        self.require_active_bot(id)?;
        let prompt = new_id();
        let session = self.existing(id)?;
        session.name_after(&text);
        session.queue.add(prompt, text);
        self.try_again(id);
        if steer {
            self.steer(id, prompt);
        }
        Ok(())
    }

    /// Gives the agent a prompt at once, in the middle of its turn or although it has reached a
    /// limit. An agent that is ready gets it anyway.
    fn steer(&mut self, id: SessionId, prompt: InputId) {
        let now = self.now();
        let session = self.ledger.workbench().session(id);
        if session.is_some_and(|session| {
            is_in_turn(&session.state) || session.state.waits_until(now).is_some()
        }) {
            self.send_prompt(id, prompt);
        }
    }

    /// What kept the agent from starting may be gone, now that the user wants something of it.
    fn try_again(&mut self, id: SessionId) {
        let now = self.now();
        if let Ok(session) = self.existing(id)
            && matches!(session.state, SessionState::CannotStart(_))
        {
            session.hear(Signal::Exited, now);
        }
    }

    fn interrupt(&mut self, id: SessionId) -> Result<(), Refused> {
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
        }
        Ok(())
    }

    /// Starts the program of a session, or again if it is just ending.
    pub fn resume(&mut self, id: SessionId) -> Result<(), Refused> {
        self.require_active_bot(id)?;
        if let Some(program) = self.programs.get(&id) {
            if program.is_ending() {
                self.end_program(id, true);
            }
            return Ok(());
        }
        let session = self.known(id)?;
        // Without a conversation there is nothing to go on with.
        let nudge = match session.state {
            SessionState::Stopped { interrupted: true } if session.native_id.is_some() => {
                Some(Nudge::GoOn)
            }
            _ => None,
        };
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

    pub fn delete_session(&mut self, id: SessionId) {
        self.ledger.delete_session(id);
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

    fn require_active_bot(&self, id: SessionId) -> Result<(), Refused> {
        let workbench = self.ledger.workbench();
        let bot = workbench.session(id).and_then(Session::bot);
        match bot.and_then(|bot| workbench.bot(bot)) {
            Some(bot) if bot.paused => Err(Refused::BotPaused),
            _ => Ok(()),
        }
    }

    /// The mode for a session with this agent: the one that is `wanted`, or else the one chosen
    /// for the agent, or else the only one it has.
    pub fn mode(&self, agent: &AgentId, wanted: Option<Mode>) -> Result<Mode, Obstacle> {
        let (_, profile) = self
            .agent(agent)
            .ok_or_else(|| Obstacle::UnknownAgent(agent.0.clone()))?;
        let has = |mode: &Mode| profile.capabilities(*mode).is_some();
        let settings: AgentSettings = self.setting(AgentSettings::NAME);
        let candidates = match wanted {
            Some(mode) => vec![mode],
            None => vec![settings.mode(agent), Mode::Chat, Mode::Terminal],
        };
        candidates.into_iter().find(has).ok_or(Obstacle::NoSuchMode)
    }

    pub fn check_permission(
        &self,
        agent: &AgentId,
        mode: Mode,
        permission: PermissionMode,
    ) -> Result<(), Refused> {
        let profile = self.agent(agent).map(|(_, profile)| profile);
        let capabilities = profile.as_ref().and_then(|it| it.capabilities(mode));
        let has = capabilities.is_some_and(|it| it.permissions.contains(&permission));
        has.then_some(()).ok_or(Refused::NoSuchPermission)
    }

    /// Lets every session do what it can do next.
    pub fn go_on(&mut self) {
        if self.quitting {
            return;
        }
        let limit = self.setting::<Limits>(Limits::NAME).sessions;
        let workbench = self.ledger.workbench();
        let paused: HashSet<BotId> = workbench
            .bots
            .iter()
            .filter(|bot| bot.paused)
            .map(|bot| bot.id)
            .collect();
        let sessions = workbench.sessions.iter();
        let next: Vec<_> = sessions
            .filter(|session| session.bot().is_none_or(|bot| !paused.contains(&bot)))
            .filter_map(|session| self.next(session))
            .collect();
        for Next {
            session,
            step,
            by_user,
        } in next
        {
            if !by_user && self.sessions_at_work() >= limit {
                continue;
            }
            match step {
                Step::Start => self.start_program(session, None),
                Step::Prompt(prompt) => self.send_prompt(session, prompt),
                Step::Nudge(nudge) => {
                    if let Some(program) = self.programs.get_mut(&session) {
                        program.nudge = None;
                    }
                    self.send_nudge(session, nudge);
                }
                Step::Restart => self.end_program(session, true),
            }
        }
    }

    /// What a session can do now, if anything.
    fn next(&self, session: &Session) -> Option<Next> {
        let now = self.now();
        let next = |step, by_user| {
            Some(Next {
                session: session.id,
                step,
                by_user,
            })
        };
        let prompt = session.queue.next();
        match (&session.state, self.programs.get(&session.id)) {
            (SessionState::Stopped { .. }, None) => prompt.and_then(|_| next(Step::Start, true)),
            (state @ SessionState::Idle(_), Some(program))
                if can_be_sent_something(program) && state.waits_until(now).is_none() =>
            {
                if program.outdated {
                    next(Step::Restart, true)
                } else if let Some(nudge) = program.nudge {
                    next(Step::Nudge(nudge), nudge == Nudge::GoOn)
                } else {
                    prompt.and_then(|prompt| next(Step::Prompt(prompt), true))
                }
            }
            _ => None,
        }
    }

    /// How many sessions are in a turn, or about to begin one.
    fn sessions_at_work(&self) -> usize {
        let at_work = |(id, program): &(&SessionId, &Program)| {
            let session = self.ledger.workbench().session(**id);
            program.is_sent_something() || session.is_some_and(|session| session.state.is_running())
        };
        self.programs.iter().filter(at_work).count()
    }
}

/// Whether the agent is in the middle of a turn, as far as mia knows.
fn is_in_turn(state: &SessionState) -> bool {
    state.is_running() && *state != SessionState::Starting
}

fn can_be_sent_something(program: &Program) -> bool {
    program.is_open() && !program.is_sent_something()
}
