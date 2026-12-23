//! The agents' programs: how they are started, listened to and ended.

use std::{collections::HashMap, fs, io, mem, path::PathBuf, sync::Arc};

use mia_agents::{
    Agent, Author, Cli, CliError, Connection, Input, Mia, OpenError, Settings, Setup, View,
};
use mia_bridge::{Bridge, HookInput, HookOutput, Responder};
use mia_domain::{
    AgentId, AgentPreferences, AgentSettings, Bot, Crash, Entry, Event, InputId, Mode, ModelSpec,
    Notice, Nudge, Obstacle, Outcome, Refused, Role, Session, SessionId, SessionState, Signal,
    TrustedFolder, Update,
};
use mia_store::BotFolder;
use mia_terminal::{Exit, Palette, Size, Terminal};

use crate::{
    core::{Core, new_id},
    instructions,
};

/// The program behind a session.
pub struct Program {
    /// Tells it apart from those the session had before, which may still have something to say.
    life: Life,
    state: ProgramState,
    /// The agent's own interface in Terminal mode.
    pub terminal: Option<Arc<Terminal>>,
    settings: Settings,
    /// What the agent was given and has not begun with.
    sent: HashMap<InputId, Sent>,
    /// What mia itself has to say as soon as the agent is idle.
    pub nudge: Option<Nudge>,
    /// The user wants to stop a turn that the agent has not begun yet.
    pub interrupt_soon: bool,
    /// The program was started with something that has changed since.
    pub outdated: bool,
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

#[derive(Clone, Copy)]
enum Sent {
    Prompt,
    Nudge(Nudge),
}

impl Program {
    /// Whether the agent has been given something that it has not begun with.
    pub fn is_sent_something(&self) -> bool {
        !self.sent.is_empty()
    }

    pub fn is_open(&self) -> bool {
        matches!(self.state, ProgramState::Open(_))
    }

    pub fn is_ending(&self) -> bool {
        matches!(self.state, ProgramState::Ending { .. })
    }

    /// What a program that has ended on a terminal left there.
    fn last_words(&self) -> Crash {
        let Some(terminal) = &self.terminal else {
            return Crash::default();
        };
        Crash {
            code: match terminal.exit() {
                Some(Exit::Code(code)) => Some(code),
                _ => None,
            },
            words: terminal.screen().text(),
        }
    }
}

impl Core {
    /// Starts the agent of a session that has no program.
    pub fn start_program(&mut self, id: SessionId, nudge: Option<Nudge>) {
        let now = self.now();
        let Some(session) = self.ledger.workbench().session(id).cloned() else {
            return;
        };
        let launch = match self.launch(&session) {
            Ok(launch) => launch,
            Err(obstacle) => return self.cannot_start(id, obstacle),
        };
        let life = Life(new_id());
        let program = Program {
            life,
            state: ProgramState::Starting(Vec::new()),
            terminal: None,
            settings: launch.settings.clone(),
            sent: HashMap::new(),
            nudge,
            interrupt_soon: false,
            outdated: false,
        };
        self.programs.insert(id, program);
        if let Some(session) = self.ledger.edit::<Session>(id) {
            session.enter(SessionState::Starting, now);
        }

        let inbox = self.inbox.clone();
        let hear = move |update| inbox.put(move |core| core.hear(id, life, update));
        let inbox = self.inbox.clone();
        let show = move |terminal| inbox.put(move |core| core.show_terminal(id, life, terminal));
        self.in_background(
            move || launch.open(Box::new(hear), &show),
            move |core, opened| core.opened(id, life, opened),
        );
    }

    /// Gathers what the agent of a session needs to start.
    fn launch(&self, session: &Session) -> Result<Launch, Obstacle> {
        let id = &session.agent.agent;
        let (agent, profile) = self
            .agent(id)
            .ok_or_else(|| Obstacle::UnknownAgent(id.0.clone()))?;
        if profile.capabilities(session.mode).is_none() {
            return Err(Obstacle::NoSuchMode);
        }
        let mut agents: AgentSettings = self.setting(AgentSettings::NAME);
        let bot = session
            .bot()
            .and_then(|bot| self.ledger.workbench().bot(bot))
            .map(|bot| Ok((bot.clone(), self.ledger.bot_folder(bot.id)?)))
            .transpose()
            .map_err(failed)?;
        Ok(Launch {
            agent: agent.clone(),
            installation: agents.agents.remove(id).unwrap_or_default(),
            folder: self.folder(session)?,
            bot,
            session: session.id,
            role: session.role,
            mode: session.mode,
            private: self.private.join(session.id.to_string()),
            resume: session.native_id.clone(),
            settings: settings(session),
            bridge: self.bridge.clone(),
            program: self.program.clone(),
        })
    }

    /// Where the agent of a session works. Only a project that the user trusts has a folder.
    fn folder(&self, session: &Session) -> Result<TrustedFolder, Obstacle> {
        match session.role {
            Role::Home(bot) | Role::Run { bot, .. } => {
                let folder = self.ledger.bot_folder(bot).map_err(failed)?;
                Ok(TrustedFolder::made_by_mia(folder.path()))
            }
            Role::Direct | Role::Worker { .. } => {
                let project = session
                    .project
                    .and_then(|project| self.ledger.workbench().project(project))
                    .ok_or(Obstacle::NoProject)?;
                project.folder().ok_or(Obstacle::NotTrusted)
            }
        }
    }

    fn cannot_start(&mut self, id: SessionId, obstacle: Obstacle) {
        let now = self.now();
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
        if let Some(program) = self.alive(id, life) {
            program.terminal = Some(terminal);
            self.lookers_on.stale.insert(id);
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
            }
            (Ok(_), _) => {}
            (Err(obstacle), state) => {
                let unwanted = matches!(state, ProgramState::Ending { .. });
                self.programs.remove(&id);
                self.bridge.revoke(id);
                if unwanted {
                    self.program_is_gone(id);
                } else {
                    self.cannot_start(id, obstacle);
                }
            }
        }
        self.stirred = true;
    }

    /// Passes on what the user has changed since the agent was given its settings.
    pub fn apply_settings(&mut self, id: SessionId) {
        let Some(session) = self.ledger.workbench().session(id) else {
            return;
        };
        let wanted = settings(session);
        if let Some(program) = self.programs.get_mut(&id)
            && let ProgramState::Open(connection) = &program.state
            && program.settings != wanted
        {
            let connection = connection.clone();
            program.settings = wanted.clone();
            // An agent with its own interface takes no settings from mia while it runs.
            program.outdated |= program.terminal.is_some();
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
                if let Signal::Ended(outcome) = &signal {
                    self.turn_ended(id, outcome);
                }
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.hear(signal, now);
                }
            }
            Update::NativeId(name) => {
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.native_id = Some(name);
                }
            }
            Update::Taken(input) => self.taken(id, input),
            Update::Entry(entry) => self.ledger.record(id, Event { at: now, entry }),
            Update::Permission(permission) => {
                if let Some(program) = self.programs.get_mut(&id) {
                    program.settings.permission = permission;
                }
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.permission = permission;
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
        if mem::take(&mut program.interrupt_soon)
            && let Some(connection) = self.connection(id)
        {
            self.after_saving(move || connection.interrupt());
        }
        let Some(session) = self.ledger.edit::<Session>(id) else {
            return;
        };
        if !matches!(session.state, SessionState::Asking(_)) {
            session.hear(Signal::Working, now);
        }
        let entry = match sent {
            Sent::Prompt => session.queue.take(input).map(Entry::User),
            Sent::Nudge(nudge) => Some(Entry::Notice(Notice::Nudged(nudge))),
        };
        if let Some(entry) = entry {
            self.ledger.record(id, Event { at: now, entry });
        }
    }

    fn turn_ended(&mut self, id: SessionId, outcome: &Outcome) {
        if *outcome == Outcome::Interrupted
            && let Some(program) = self.programs.get_mut(&id)
        {
            program.sent.clear();
        }
        if let Some(session) = self.ledger.edit::<Session>(id) {
            session.queue.turn_ended(outcome);
        }
    }

    fn exited(&mut self, id: SessionId) {
        let Some(program) = self.programs.remove(&id) else {
            return;
        };
        self.bridge.revoke(id);
        let session = self.ledger.workbench().session(id);
        let was_ready = session.is_none_or(|session| session.state != SessionState::Starting);
        if was_ready || program.is_ending() {
            self.program_is_gone(id);
        } else {
            self.cannot_start(id, Obstacle::Crashed(program.last_words()));
        }
        if self.quitting {
            self.leaving.extend(program.terminal);
        } else if matches!(program.state, ProgramState::Ending { restart: true }) {
            // Its bot may have been paused in the meantime.
            let _ = self.resume(id);
        }
    }

    /// Takes note that a session has no program any more.
    pub fn program_is_gone(&mut self, id: SessionId) {
        let now = self.now();
        self.stirred = true;
        match self.ledger.edit::<Session>(id) {
            Some(session) => session.program_ended(now),
            None => self.forget(id),
        }
    }

    /// Asks the program of a session to end, and starts it again afterwards if that is wanted.
    pub fn end_program(&mut self, id: SessionId, restart: bool) {
        if let Some(program) = self.programs.get_mut(&id) {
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
        if let Some(text) = session.and_then(|session| session.queue.send(prompt)) {
            self.send(id, Sent::Prompt, prompt, text, Author::User);
        }
    }

    pub fn send_nudge(&mut self, id: SessionId, nudge: Nudge) {
        let text = instructions::nudge(nudge).to_owned();
        self.send(id, Sent::Nudge(nudge), new_id(), text, Author::Other);
    }

    fn send(&mut self, id: SessionId, sent: Sent, input: InputId, text: String, author: Author) {
        let Some(program) = self.programs.get_mut(&id) else {
            return;
        };
        let ProgramState::Open(connection) = &program.state else {
            return;
        };
        let connection = connection.clone();
        program.sent.insert(input, sent);
        self.after_saving(move || {
            connection.send(Input {
                id: input,
                text,
                author,
            });
        });
    }

    /// The way to talk to the agent, if it is there and wanted.
    pub fn connection(&self, id: SessionId) -> Option<Arc<dyn Connection>> {
        match &self.programs.get(&id)?.state {
            ProgramState::Open(connection) => Some(connection.clone()),
            _ => None,
        }
    }

    /// Asks an agent for its models.
    pub fn ask_for_models(
        &mut self,
        id: &AgentId,
        answer: async_channel::Sender<Result<Vec<ModelSpec>, Refused>>,
    ) {
        let Some((agent, _)) = self.agent(id) else {
            let _ = answer.try_send(Err(Obstacle::UnknownAgent(id.0.clone()).into()));
            return;
        };
        let agent = agent.clone();
        let mut agents: AgentSettings = self.setting(AgentSettings::NAME);
        let installation = agents.agents.remove(id).unwrap_or_default();
        let folder = self.private.join("nobody");
        let ask = move || {
            let cli = find(&*agent, installation)?;
            mia_store::create_folder(&folder).map_err(failed)?;
            agent.models(&cli, &folder).map_err(obstacle)
        };
        self.in_background(ask, move |_, models| {
            let _ = answer.try_send(models.map_err(Refused::Agent));
        });
    }

    /// Clears away what is left of a session that was deleted.
    pub fn forget(&mut self, id: SessionId) {
        self.lives.remove(&id);
        let folder = self.private.join(id.to_string());
        self.in_background(
            // It may never have been there.
            move || drop(fs::remove_dir_all(folder)),
            |_, ()| {},
        );
    }
}

/// Everything an agent needs to start, so that it can do so on another thread.
struct Launch {
    agent: Arc<dyn Agent>,
    installation: AgentPreferences,
    folder: TrustedFolder,
    /// The bot that works or talks here.
    bot: Option<(Bot, BotFolder)>,
    session: SessionId,
    role: Role,
    mode: Mode,
    private: PathBuf,
    resume: Option<String>,
    settings: Settings,
    bridge: Arc<Bridge>,
    program: PathBuf,
}

impl Launch {
    fn open(
        self,
        updates: mia_agents::Updates,
        show: &dyn Fn(Arc<Terminal>),
    ) -> Result<Box<dyn Connection>, Obstacle> {
        let cli = find(&*self.agent, self.installation)?;
        mia_store::create_folder(&self.private).map_err(failed)?;
        let bot = self.bot.as_ref().map(|(bot, folder)| (bot, folder));
        let setup = Setup {
            instructions: instructions::of(self.role, bot)
                .map_err(|error| Obstacle::Failed(error.to_string()))?,
            folder: self.folder,
            private: self.private,
            resume: self.resume,
            settings: self.settings,
            mia: Mia {
                program: self.program,
                access: self.bridge.grant(self.session, self.role),
            },
        };
        let start = |command: mia_terminal::Command| {
            // Whoever shows the terminal gives it their own size and colours.
            let terminal = Terminal::spawn(&command, Size::default(), Palette::dark())?;
            let terminal = Arc::new(terminal);
            show(terminal.clone());
            Ok(terminal)
        };
        let view = match self.mode {
            Mode::Chat => View::Chat,
            Mode::Terminal => View::Terminal(&start),
        };
        let opened = self.agent.open(&cli, setup, view, updates);
        opened.map_err(obstacle)
    }
}

fn obstacle(error: OpenError) -> Obstacle {
    match error {
        OpenError::NoSuchMode => Obstacle::NoSuchMode,
        OpenError::ConversationLost => Obstacle::ConversationLost,
        OpenError::Refused(words) => Obstacle::Refused(words),
        OpenError::Crashed(crash) => Obstacle::Crashed(crash),
        OpenError::TimedOut => Obstacle::TimedOut,
        OpenError::StillOpen | OpenError::Io(_) => Obstacle::Failed(error.to_string()),
    }
}

/// Finds the user's installation of an agent. This runs its program.
fn find(agent: &dyn Agent, installation: AgentPreferences) -> Result<Cli, Obstacle> {
    let AgentPreferences {
        program,
        environment,
        ..
    } = installation;
    let cli = Cli::find(
        &agent.profile(),
        program.as_deref(),
        environment.into_iter().collect(),
    );
    cli.map_err(|error| match error {
        CliError::Missing(program) => Obstacle::NotInstalled(program),
        CliError::Broken { program, reason } => Obstacle::Broken {
            program: program.display().to_string(),
            reason,
        },
        CliError::TooOld {
            program,
            found,
            needed,
        } => Obstacle::TooOld {
            program: program.display().to_string(),
            found: found.to_string(),
            needed: needed.to_string(),
        },
    })
}

fn settings(session: &Session) -> Settings {
    Settings {
        selection: session.agent.selection.clone(),
        permission: session.permission,
    }
}

fn failed(error: io::Error) -> Obstacle {
    Obstacle::Failed(error.to_string())
}
