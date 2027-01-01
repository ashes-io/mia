//! The agents' programs: what goes on from their start until they are gone.

use std::{
    collections::{HashMap, HashSet},
    fs, mem,
    sync::Arc,
};

use jiff::{SignedDuration, Timestamp};
use mia_agents::{Author, Connection, Input, Settings};
use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentCommand, Cancel, Cause, Crash, Delivery, Entry, Event, InputId, MemoryId, MessageId,
    NoReport, Notice, Nudge, Obstacle, Outcome, Passage, Session, SessionId, SessionState, Signal,
    ToolEnd, ToolKind, Update, Word, Worktree,
};
use mia_terminal::{Exit, Terminal, Typed};

use crate::{
    core::{Core, new_id},
    instructions,
    launch::Launch,
    memory::MemorySnapshot,
    stopwatch::Stopwatch,
};

/// How long an agent on its terminal may take to get ready, or to begin with what it was given,
/// before the user is asked to look. Most take a few seconds, on a busy disk up to 40.
const PATIENCE: SignedDuration = SignedDuration::from_mins(1);

/// The program behind a session.
pub struct Program {
    /// Tells it apart from those the session had before, which may still have something to say.
    life: Life,
    state: ProgramState,
    /// The agent's own interface in Terminal mode.
    pub terminal: Option<Arc<Terminal>>,
    /// The agent has been ready at least once.
    was_ready: bool,
    /// When the agent on its terminal should have reacted to what has happened last.
    pub reacts_by: Option<Timestamp>,
    /// The transcript says that the conversation went on there.
    is_noted: bool,
    pub instructions: String,
    pub tools: Vec<String>,
    settings: Settings,
    /// What the agent was given and has not begun with.
    sent: HashMap<InputId, Sent>,
    /// What mia itself has to say as soon as the agent is idle.
    pub nudge: Option<Nudge>,
    /// The user wants to stop a turn that the agent has not begun yet.
    pub interrupt_soon: bool,
    /// The program was started with something that has changed since.
    pub outdated: bool,
    /// The one job of the session is over, so that its program ends with this turn.
    pub is_done: bool,
    /// A worker was asked for its report, and has heard nothing else since.
    pub is_reminded: bool,
    /// When the agent last woke somebody on the board in its current turn.
    pub woke_on_board: Option<Timestamp>,
    /// It has been told that its context is nearly full.
    pub knows_it_is_full: bool,
    /// The questions that the agent has read and neither answered nor was reminded of.
    pub questions: Vec<MessageId>,
    /// The first line of what the agent has said last in this turn.
    pub said: Option<String>,
    /// What the user has said last, until a chain follows from it.
    pub word: Option<Word>,
    /// What the user had typed into the terminal when the agent last began a turn.
    typed: Typed,
    stopwatch: Stopwatch,
    crash: Option<Crash>,
    /// Stops what is done for the program before it runs.
    cancel: Cancel,
    /// Outputs of mia's own tools in this turn, when the adapter cannot mark those calls itself.
    unmarked_acts: Vec<Option<String>>,
    /// Shared memory revisions last seen by this program.
    pub seen_memory: MemorySnapshot,
    /// Memory record IDs already injected at startup (excluded from per-turn auto-recall).
    pub injected_memory_ids: HashSet<MemoryId>,
}

enum ProgramState {
    /// Holds what the agent's hooks say until there is a connection to pass it on to.
    Starting(Vec<(HookInput, Responder<HookOutput>)>),
    Open(Arc<dyn Connection>),
    /// It was asked to end, and has not said yet that it did.
    Ending {
        restart: bool,
    },
}

#[derive(Clone, Copy, PartialEq)]
struct Life(InputId);

/// Something that was given to an agent.
pub enum Sent {
    Prompt,
    /// With what the transcript is going to say about it.
    Run(Entry),
    Mail(Vec<MessageId>),
    Nudge(Nudge),
}

impl Program {
    /// Whether there is no way to talk to the agent yet, although it may say already that it is
    /// ready.
    pub fn is_starting(&self) -> bool {
        matches!(self.state, ProgramState::Starting(_))
    }

    /// Whether the agent has been given something that it has not begun with.
    pub fn is_sent_something(&self) -> bool {
        !self.sent.is_empty()
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, ProgramState::Open(_))
    }

    /// Whether the user has typed something in the terminal since the agent last began a turn.
    pub fn has_draft(&self) -> bool {
        let terminal = self.terminal.as_ref();
        terminal.is_some_and(|terminal| terminal.typed_since(self.typed))
    }

    /// The agent has said something about its state.
    fn reacted(&mut self, signal: &Signal, now: Timestamp) {
        let Some(terminal) = &self.terminal else {
            self.was_ready = true;
            return;
        };
        // It may still have to get ready, or to begin with something it was given.
        self.reacts_by = Some(now + PATIENCE);
        if matches!(signal, Signal::Starting | Signal::Asking(_)) || self.was_ready {
            return;
        }
        self.was_ready = true;
        // The user has answered what it asked before.
        self.typed = terminal.entered();
    }

    pub fn is_ending(&self) -> bool {
        matches!(self.state, ProgramState::Ending { .. })
    }

    /// Notes that mia has carried out a tool call of its own, if the adapter cannot mark it.
    pub fn note_act(&mut self, output: Option<&str>) {
        if let ProgramState::Open(connection) = &self.state
            && !connection.marks_own_tools()
        {
            let output = output.map(|text| text.replace("\r\n", "\n").trim_end().to_owned());
            self.unmarked_acts.push(output);
        }
    }

    /// Drops the act that this tool entry repeats, if it is one of mia's own.
    fn take_unmarked_act(&mut self, entry: &Entry) -> bool {
        let Entry::Tool { call, end, output } = entry else {
            return false;
        };
        if *end != ToolEnd::Succeeded
            || call.kind != ToolKind::Other
            || !call.changes.is_empty()
            || !mia_bridge::may_be_mias(&call.title)
        {
            return false;
        }
        let matches = |expected: &Option<String>| {
            output.is_empty()
                || expected.as_deref().is_some_and(|expected| {
                    output == expected
                        || (!expected.is_empty()
                            && (output.contains(expected)
                                || serde_json::to_string(expected).ok().is_some_and(|escaped| {
                                    output.contains(&escaped[1..escaped.len() - 1])
                                })))
                })
        };
        let Some(index) = self.unmarked_acts.iter().position(matches) else {
            return false;
        };
        self.unmarked_acts.remove(index);
        true
    }

    /// What a program that has ended by itself had to say, or left on its terminal.
    fn last_words(&self) -> Crash {
        match (&self.crash, &self.terminal) {
            (Some(crash), _) => crash.clone(),
            (None, Some(terminal)) => Crash {
                code: match terminal.exit() {
                    Some(Exit::Code(code)) => Some(code),
                    _ => None,
                },
                words: terminal.screen().text(),
            },
            (None, None) => Crash::default(),
        }
    }
}

/// How many characters of a line a history shows at most.
const LINE: usize = 300;

impl Core {
    /// Starts the agent of a session that has no program.
    pub fn start_program(&mut self, id: SessionId, nudge: Option<Nudge>) {
        let now = self.now();
        let Some(session) = self.ledger.workbench().session(id).cloned() else {
            return;
        };
        let mut launch = match self.launch(&session) {
            Ok(launch) => launch,
            Err(obstacle) => return self.cannot_start(id, obstacle),
        };
        launch.leash.tap = self.tap(id);
        let life = Life(new_id());
        let cancel = launch.leash.cancel.clone();
        let seen_memory = self.memory_snapshot_for(id);
        let injected_memory_ids = launch.injected_memory_ids.iter().copied().collect();
        let program = Program {
            life,
            state: ProgramState::Starting(Vec::new()),
            terminal: None,
            was_ready: false,
            reacts_by: None,
            is_noted: false,
            instructions: launch.instructions.clone(),
            tools: launch.tools.clone(),
            settings: launch.settings.clone(),
            sent: HashMap::new(),
            nudge,
            interrupt_soon: false,
            outdated: false,
            is_done: false,
            is_reminded: false,
            woke_on_board: None,
            knows_it_is_full: false,
            questions: Vec::new(),
            word: None,
            typed: Typed::default(),
            stopwatch: Stopwatch::default(),
            crash: None,
            said: None,
            cancel,
            unmarked_acts: Vec::new(),
            seen_memory,
            injected_memory_ids,
        };
        self.programs.insert(id, program);
        if let Some(session) = self.ledger.edit::<Session>(id) {
            session.enter(SessionState::Starting, now);
        }

        if session.is_worker() && session.worktree.is_none() {
            let plan = move || launch.plan(&session.title);
            self.in_background(plan, move |core, planned| match planned {
                Ok((launch, worktree)) => {
                    if let Some(session) = core.ledger.edit::<Session>(id) {
                        session.worktree = Some(worktree);
                    }
                    core.open(id, life, launch);
                }
                Err(obstacle) => core.opened(id, life, Err(obstacle)),
            });
        } else {
            self.open(id, life, launch);
        }
    }

    fn open(&mut self, id: SessionId, life: Life, launch: Launch) {
        let inbox = self.inbox.clone();
        let hear = move |update| inbox.put(move |core| core.hear(id, life, update));
        let inbox = self.inbox.clone();
        let show = move |terminal| inbox.put(move |core| core.show_terminal(id, life, terminal));
        self.in_background(
            move || launch.open(Box::new(hear), &show),
            move |core, opened| core.opened(id, life, opened),
        );
    }

    fn cannot_start(&mut self, id: SessionId, obstacle: Obstacle) {
        let now = self.now();
        self.runs_cannot_start(id, &obstacle);
        let why = format!("It could not be started: {obstacle}.");
        self.give_up(id, NoReport::NotStarted, &why);
        if let Some(session) = self.ledger.edit::<Session>(id) {
            session.enter(SessionState::CannotStart(obstacle), now);
        }
        self.stirred = true;
    }

    /// The program of a session, if it is still the same one.
    fn alive(&mut self, id: SessionId, life: Life) -> Option<&mut Program> {
        self.programs
            .get_mut(&id)
            .filter(|program| program.life == life)
    }

    fn show_terminal(&mut self, id: SessionId, life: Life, terminal: Arc<Terminal>) {
        let reacts_by = self.now() + PATIENCE;
        if let Some(program) = self.alive(id, life) {
            program.terminal = Some(terminal);
            program.reacts_by = Some(reacts_by);
            self.lookers_on.stale.insert(id);
        }
    }

    /// Notices the agents that should have reacted by now. Something on their terminals may keep
    /// them from it, and only the user can see that.
    pub fn look_for_the_silent(&mut self) {
        let now = self.now();
        for (id, program) in &mut self.programs {
            if program.reacts_by.take_if(|time| *time <= now).is_none() {
                continue;
            }
            let Some(session) = self.ledger.edit::<Session>(*id) else {
                continue;
            };
            let is_silent = match session.state {
                SessionState::Starting => true,
                // What it was given waits while the user is typing.
                SessionState::Idle(_) => program.is_sent_something() && !program.has_draft(),
                _ => false,
            };
            if is_silent {
                session.enter(SessionState::Unresponsive, now);
                self.stirred = true;
            }
        }
    }

    fn opened(&mut self, id: SessionId, life: Life, opened: Result<Box<dyn Connection>, Obstacle>) {
        // A program that is already gone, or no longer wanted, ends with its connection.
        let Some(program) = self.alive(id, life) else {
            return;
        };
        match (opened, &mut program.state) {
            (Ok(connection), ProgramState::Starting(hooks)) => {
                let connection: Arc<dyn Connection> = connection.into();
                for (input, responder) in hooks.drain(..) {
                    connection.hook(input, responder);
                }
                program.state = ProgramState::Open(connection);
                self.apply_settings(id);
                // The user may have changed that meanwhile, too.
                if let Some(session) = self.ledger.workbench().session(id).cloned() {
                    let browser = self.has_browser(&session);
                    self.bridge.offer_browser(id, browser);
                    let tools = self.session_tools(&session, browser);
                    if let Some(program) = self.programs.get_mut(&id) {
                        program.tools = tools;
                    }
                }
            }
            (Ok(_), _) => {}
            (Err(obstacle), _) => self.ended(id, Some(obstacle)),
        }
        self.stirred = true;
    }

    /// Passes on what the user has changed since the agent was given its settings.
    pub fn apply_settings(&mut self, id: SessionId) {
        let Some(session) = self.ledger.workbench().session(id) else {
            return;
        };
        let wanted = self.settings_for(session);
        let profile = self.agent(&session.agent.agent).map(|(_, profile)| profile);
        let capabilities = profile
            .as_ref()
            .and_then(|it| it.capabilities(session.mode));
        let takes_settings = capabilities.is_some_and(|it| it.takes_settings);
        if let Some(program) = self.programs.get_mut(&id)
            && let ProgramState::Open(connection) = &program.state
            && program.settings != wanted
        {
            let connection = connection.clone();
            program.settings = wanted.clone();
            program.outdated |= !takes_settings;
            self.after_saving(move || connection.change(wanted));
        }
    }

    /// The agent has something to tell.
    fn hear(&mut self, id: SessionId, life: Life, update: Update) {
        if self.alive(id, life).is_none() {
            return;
        }
        let now = self.now();
        self.lives.entry(id).or_default().apply(&update);
        self.lookers_on.stale.insert(id);
        match update {
            Update::Signal(Signal::Exited) => self.exited(id),
            Update::Signal(signal) => {
                self.stirred = true;
                if let Some(program) = self.programs.get_mut(&id) {
                    program.reacted(&signal, now);
                }
                match &signal {
                    Signal::Ended(outcome) => self.turn_ended(id, outcome),
                    Signal::Working => self.turn_goes_on(id),
                    _ => {}
                }
                let has_ended = matches!(signal, Signal::Ended(_));
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.hear(signal, now);
                }
                if has_ended {
                    self.look_after_turn(id);
                    self.let_it_try_again(id);
                    self.hand_on(id);
                }
            }
            Update::NativeId(name) => {
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.native_id = Some(name);
                }
            }
            Update::Taken(input) => self.taken(id, input),
            Update::Permission(permission) => {
                if let Some(program) = self.programs.get_mut(&id) {
                    program.settings.permission = permission;
                }
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.permission = permission;
                }
            }
            Update::Entry(entry) => {
                if let Entry::Notice(Notice::Crashed(crash)) = &entry
                    && let Some(program) = self.programs.get_mut(&id)
                {
                    program.crash = Some(crash.clone());
                }
                if let Entry::Passage(Passage::Text(text)) = &entry
                    && let Some(program) = self.programs.get_mut(&id)
                {
                    program.said = first_line(text);
                }
                self.worktrees.touch(id);
                if let Entry::Ended {
                    usage: Some(usage), ..
                } = &entry
                {
                    let today = self.today();
                    if let Some(session) = self.ledger.edit::<Session>(id) {
                        session.spent.add(today, usage);
                    }
                    self.use_tokens(id, usage);
                }
                let watch = self.programs.get_mut(&id).map(|it| &mut it.stopwatch);
                let took = watch.and_then(|watch| watch.read(&entry, now));
                if self
                    .programs
                    .get_mut(&id)
                    .is_some_and(|program| program.take_unmarked_act(&entry))
                {
                    return;
                }
                let event = Event {
                    took,
                    ..Event::new(now, entry)
                };
                self.record(id, event);
            }
            Update::Running(running) => {
                if let Some(program) = self.programs.get_mut(&id) {
                    program.stopwatch.runs(&running, now);
                }
            }
            // The rest is only about this moment.
            _ => {}
        }
    }

    /// The agent has begun with something it was given.
    fn taken(&mut self, id: SessionId, input: InputId) {
        let now = self.now();
        let Some(program) = self.programs.get_mut(&id) else {
            return;
        };
        let Some(sent) = program.sent.remove(&input) else {
            return;
        };
        program.said = None;
        program.is_reminded = matches!(sent, Sent::Nudge(Nudge::ReportMissing));
        program.woke_on_board = None;
        program.knows_it_is_full |= matches!(sent, Sent::Nudge(Nudge::ContextFull));
        if mem::take(&mut program.interrupt_soon)
            && let Some(connection) = self.connection(id)
        {
            self.after_saving(move || connection.interrupt());
        }
        self.note_terminal(id);
        let Some(session) = self.ledger.edit::<Session>(id) else {
            return;
        };
        if !matches!(session.state, SessionState::Asking(_)) {
            session.hear(Signal::Working, now);
        }
        let entry = match sent {
            Sent::Prompt => {
                let Some(prompt) = session.queue.take(input) else {
                    return;
                };
                session.wish = prompt.words.wish;
                self.user_spoke(id, prompt.chain, Some(prompt.words.clone()));
                Entry::User(prompt.words)
            }
            Sent::Run(entry) => {
                // Whatever the bot sends from now on follows from this, and not from the user.
                session.cause = Some(Cause::new(new_id()));
                if let Some(program) = self.programs.get_mut(&id) {
                    program.word = None;
                }
                entry
            }
            Sent::Mail(messages) => return self.delivered(id, messages),
            Sent::Nudge(nudge) => {
                match &nudge {
                    Nudge::ReplyMissing(question) => self.begins_with(id, *question),
                    Nudge::Pages(news) => session.page_requests.told(news),
                    Nudge::GoOn | Nudge::ReportMissing | Nudge::Silence | Nudge::ContextFull => {}
                }
                Entry::Notice(Notice::Nudged(nudge))
            }
        };
        self.record(id, Event::new(now, entry));
    }

    /// Adds to the transcript of a session, and notes for which chain it was at work.
    pub fn record(&mut self, id: SessionId, event: Event) {
        let cause = self.known(id).ok().and_then(|session| session.cause);
        let chain = cause.map(|cause| cause.chain);
        self.ledger.record(id, Event { chain, ..event });
    }

    /// The agent works, by itself or with something it was given, which it has said before.
    fn turn_goes_on(&mut self, id: SessionId) {
        let Some(program) = self.programs.get_mut(&id) else {
            return;
        };
        let Some(terminal) = &program.terminal else {
            return;
        };
        let has_typed = program.has_draft();
        program.typed = terminal.typed();
        let was_idle = |session: &Session| matches!(session.state, SessionState::Idle(_));
        if has_typed && self.known(id).is_ok_and(was_idle) {
            self.user_spoke(id, None, None);
        }
        self.note_terminal(id);
    }

    /// Says in the transcript, once, that the conversation went on in the agent's own interface.
    fn note_terminal(&mut self, id: SessionId) {
        let now = self.now();
        if let Some(program) = self.programs.get_mut(&id)
            && program.terminal.is_some()
            && !mem::replace(&mut program.is_noted, true)
        {
            let entry = Entry::Notice(Notice::OnTerminal);
            self.record(id, Event::new(now, entry));
        }
    }

    fn turn_ended(&mut self, id: SessionId, outcome: &Outcome) {
        if let Some(program) = self.programs.get_mut(&id) {
            program.unmarked_acts.clear();
        }
        // An agent that is interrupted drops what it had not begun with.
        if *outcome == Outcome::Interrupted {
            self.take_back_mail(id, Delivery::Waiting);
        }
        if let Some(session) = self.ledger.edit::<Session>(id) {
            session.queue.turn_ended(outcome);
        }
        self.run_ended(id, outcome);
    }

    /// Nothing that was sent will be taken any more.
    fn take_back_mail(&mut self, id: SessionId, to: Delivery) {
        let program = self.programs.get_mut(&id);
        let sent = program.map(|program| mem::take(&mut program.sent));
        for sent in sent.into_iter().flat_map(HashMap::into_values) {
            if let Sent::Mail(messages) = sent {
                self.advance(&messages, to);
            }
        }
    }

    fn exited(&mut self, id: SessionId) {
        let program = self.programs.get(&id).filter(|it| !it.was_ready);
        self.ended(id, program.map(|it| Obstacle::Crashed(it.last_words())));
    }

    /// The program of a session is gone, or something kept it from ever running.
    fn ended(&mut self, id: SessionId, obstacle: Option<Obstacle>) {
        self.bridge.revoke(id);
        self.take_back_mail(id, Delivery::Unconfirmed);
        let Some(program) = self.programs.get(&id) else {
            return;
        };
        let last_words = program.last_words().words;
        let was_wanted = !program.is_ending();
        match obstacle {
            Some(obstacle) if was_wanted => self.cannot_start(id, obstacle),
            _ => self.program_is_gone(id),
        }
        if was_wanted {
            let why = format!("Its program ended by itself. {last_words}");
            self.give_up(id, NoReport::ProgramEnded, why.trim());
            self.end_program(id, false);
        }
        self.is_over(id);
        if !self.settle_orphan(id) {
            self.tidy_up(id);
        }
    }

    /// A program is gone with all that it leaves behind.
    fn is_over(&mut self, id: SessionId) {
        self.stirred = true;
        let Some(program) = self.programs.remove(&id) else {
            return;
        };
        if self.quitting {
            self.leaving.extend(program.terminal);
        } else if matches!(program.state, ProgramState::Ending { restart: true }) {
            // Its bot may have been paused in the meantime.
            let _ = self.resume(id);
        } else {
            self.close_pages(id);
        }
    }

    /// The worktree of a session, unless git must not run there: it runs what the project has
    /// set up.
    pub fn trusted_worktree(&self, session: &Session) -> Option<Worktree> {
        let project = self.ledger.workbench().project(session.project?)?;
        project.folder().and(session.worktree.clone())
    }

    /// Takes note that a session has no program any more.
    pub fn program_is_gone(&mut self, id: SessionId) {
        let now = self.now();
        self.stirred = true;
        match self.ledger.edit::<Session>(id) {
            Some(session) => session.program_ended(now),
            None => self.forget(id),
        }
        self.run_ended(id, &Outcome::Interrupted);
    }

    /// Asks the program of a session to end, and starts it again afterwards if that is wanted.
    pub fn end_program(&mut self, id: SessionId, restart: bool) {
        if let Some(program) = self.programs.get_mut(&id) {
            program.cancel.cancel();
            // Dropping the connection is what ends it.
            program.state = ProgramState::Ending { restart };
        }
    }

    /// Passes on what one of the agent's hooks says.
    pub fn hook(&mut self, id: SessionId, input: HookInput, responder: Responder<HookOutput>) {
        match self.programs.get_mut(&id).map(|program| &mut program.state) {
            Some(ProgramState::Starting(hooks)) => hooks.push((input, responder)),
            Some(ProgramState::Open(connection)) => connection.hook(input, responder),
            Some(ProgramState::Ending { .. }) | None => {}
        }
    }

    /// Gives the agent a prompt from the queue.
    pub fn send_prompt(&mut self, id: SessionId, prompt: InputId) {
        if !self.programs.get(&id).is_some_and(Program::is_open) {
            return;
        }
        let session = self.ledger.edit::<Session>(id);
        let prompt = session.and_then(|session| session.queue.send(prompt));
        if let Some(mut input) = prompt.and_then(|prompt| {
            self.known(id)
                .ok()
                .map(|session| self.users_input(session, prompt))
        }) {
            // What stands behind the name of a command changes what that does.
            if !input.for_shell && AgentCommand::read(&input.text).is_none() {
                let recall = self.take_auto_recall(id, &input.text);
                input.text += &recall;
                input.text += &self.take_memory_freshness_note(id);
            }
            self.send(id, Sent::Prompt, input);
        }
    }

    pub fn send_nudge(&mut self, id: SessionId, nudge: Nudge) {
        if let Some(program) = self.programs.get_mut(&id) {
            program.nudge = None;
            program
                .questions
                .retain(|it| nudge != Nudge::ReplyMissing(*it));
        }
        let mut text = instructions::nudge(&nudge);
        if nudge == Nudge::Silence && self.known(id).ok().and_then(Session::space).is_some() {
            text += &self.how_it_goes(id);
        }
        let input = Input::new(new_id(), text, Author::Other);
        self.send(id, Sent::Nudge(nudge), input);
    }

    /// Gives the agent something to read, if it is there.
    pub fn send(&mut self, id: SessionId, sent: Sent, input: Input) {
        let now = self.now();
        let Some(program) = self.programs.get_mut(&id) else {
            return;
        };
        let ProgramState::Open(connection) = &program.state else {
            return;
        };
        let connection = connection.clone();
        program.sent.insert(input.id, sent);
        program.reacts_by = program.terminal.as_ref().map(|_| now + PATIENCE);
        self.after_saving(move || {
            connection.send(input);
        });
    }

    /// The way to talk to the agent, if it is there and wanted.
    pub fn connection(&self, id: SessionId) -> Option<Arc<dyn Connection>> {
        match &self.programs.get(&id)?.state {
            ProgramState::Open(connection) => Some(connection.clone()),
            _ => None,
        }
    }

    pub fn forget(&mut self, id: SessionId) {
        self.lives.remove(&id);
        if let Some(taps) = &mut self.taps {
            taps.remove(&id);
        }
        let browser = self.browser.clone();
        self.after_saving(move || browser.end_session(id));
        let folder = self.private.join(id.to_string());
        self.in_background(
            // It may never have been there.
            move || drop(fs::remove_dir_all(folder)),
            |_, ()| {},
        );
    }
}

/// The first line in which something stands, for a history and not for reading all of it.
fn first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(LINE).collect())
}
