//! What the tests of all adapters need: an agent among stand-ins for the rest of the world.

use std::{
    cell::OnceCell,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use mia_agents::{
    Agent, Author, Cli, Connection, Input, Leash, Mia, OpenError, Settings, Setup, View, agents,
};
use mia_bridge::{Ask, Bridge, Call, HookInput, HookOutput, Responder, ToolResult};
use mia_domain::{
    Capabilities, Entry, InputId, Inquiry, Mode, Outcome, Passage, PermissionMode, Role, Selection,
    Signal, Space, StepState, TrustedFolder, Update,
};
use mia_terminal::{Command, Key, Palette, Size, State, Terminal};
use mock_api::MockApi;
use serde_json::Value;
use tempfile::TempDir;
use uuid::Uuid;

use crate::processes::kill_all_in;

/// Far more than anything here takes, even on a busy machine.
pub const PATIENCE: Duration = Duration::from_secs(120);

/// What a model does with a tool: its name and the arguments.
type ToolUse = (&'static str, Value);

/// A CLI as its model and its configuration see it.
pub struct Subject {
    /// The agent's id.
    pub agent: &'static str,
    /// Writes the configuration into this home folder and returns the variables that make the
    /// CLI ask the server at this address. It should give up after one retry.
    pub prepare: fn(url: &str, home: &Path) -> Vec<(String, String)>,
    /// The call with which its model runs a shell command outside any sandbox in this mode. Where
    /// there is a sandbox, it has to ask for that.
    pub shell: fn(command: &str, permission: PermissionMode) -> ToolUse,
    /// The call with which its model reads a file.
    pub read: fn(file: &Path) -> ToolUse,
    /// The call with which its model creates a file.
    pub write: fn(file: &Path, content: &str) -> ToolUse,
    /// The call with which its model asks the user to pick one of these answers.
    pub question: Option<fn(question: &str, answers: &[&str]) -> ToolUse>,
    /// The call with which its model uses a tool of mia's.
    pub tool_of_mia: fn(name: &str, arguments: Value) -> (String, Value),
    /// The CLI says so when it asks its model once more. Otherwise nobody can tell whether half an
    /// answer still counts.
    pub tells_of_retries: bool,
    /// Two different choices.
    pub selections: [fn() -> Selection; 2],
    /// What a request says about the options of a selection.
    pub options: fn(&mock_api::Request) -> Value,
    /// The file in which a project describes a command "release" for this CLI, if it has such.
    pub command: Option<&'static str>,
    /// The file in which a project describes a skill "release", and the name by which that is
    /// offered.
    pub skill: (&'static str, &'static str),
    /// When its model hears of a command that the user has run.
    pub hears_of_commands: Hears,
    pub terminal: Option<OwnInterface>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Hears {
    AtOnce,
    WithTheNextWords,
    Never,
}

/// What a user of the CLI's own interface does and sees.
pub struct OwnInterface {
    /// Leaves in this home folder what is there once the user has set the CLI up and has trusted
    /// the other folder, so that it asks nothing when it starts there.
    pub set_up: fn(home: &Path, folder: &Path),
    /// Allows the tool that the CLI asks about, or takes the first answer to its question.
    pub accept: Key,
    /// The command with which the user begins another conversation.
    pub begin_again: &'static str,
    /// The command with which the user leaves.
    pub leave: &'static str,
}

/// An agent that is installed but not running, with a session's folder and tools.
pub struct Bench {
    pub mock: MockApi,
    pub agent: Box<dyn Agent>,
    pub cli: Cli,
    /// The user's home folder.
    pub home: PathBuf,
    /// Where the agent works.
    pub folder: PathBuf,
    bridge: Bridge,
    hooks: Arc<Mutex<Hooks>>,
    calls: Receiver<(Call, Responder<ToolResult>)>,
    root: TempDir,
}

impl Bench {
    pub fn new(subject: &Subject) -> Self {
        let root = tempfile::tempdir().unwrap();
        let [home, folder, _] = ["home", "work", "private"].map(|name| {
            let path = root.path().join(name);
            fs::create_dir(&path).unwrap();
            path.canonicalize().unwrap()
        });
        let mock = MockApi::start();
        let agent = agents()
            .into_iter()
            .find(|agent| agent.profile().id.0 == subject.agent)
            .expect("the agent is listed");
        if let Some(own) = &subject.terminal {
            (own.set_up)(&home, &folder);
        }
        let mut environment = (subject.prepare)(&mock.url(), &home);
        environment.push(("HOME".into(), home.to_str().unwrap().into()));
        let cli = Cli::find(&agent.profile(), None, environment).unwrap();
        let hooks = Arc::new(Mutex::new(Hooks::Early(Vec::new())));
        let (sender, calls) = mpsc::channel();
        let reported = hooks.clone();
        let bridge = Bridge::open(&root.path().join("run"), move |request| match request.ask {
            Ask::Call(call, responder) => {
                let _ = sender.send((call, responder));
            }
            Ask::Hook(input, responder) | Ask::WaitingHook(input, responder) => {
                reported.lock().unwrap().pass_on(input, responder);
            }
        });
        Self {
            mock,
            agent,
            cli,
            home,
            folder,
            bridge: bridge.unwrap(),
            hooks,
            calls,
            root,
        }
    }

    /// A new conversation in which the agent has to ask before it does anything.
    pub fn setup(&self) -> Setup {
        let bot = Role::Home(Space::without_project(Uuid::from_u128(1).into()));
        Setup {
            folder: TrustedFolder::made_by_mia(&self.folder),
            project: Some(self.project()),
            private: self.private(),
            resume: None,
            settings: Settings::default(),
            instructions: String::new(),
            mia: Mia {
                program: env!("CARGO_BIN_EXE_mia").into(),
                access: self.bridge.grant(Uuid::from_u128(2).into(), bot),
            },
            leash: Leash::default(),
        }
    }

    /// What this agent can do.
    pub fn abilities(&self, mode: Mode) -> Capabilities {
        let profile = self.agent.profile();
        let abilities = profile.capabilities(mode);
        abilities.expect("the agent has this mode").clone()
    }

    /// A project of the user, beside the folder in which the agent works.
    pub fn project(&self) -> TrustedFolder {
        let project = self.root.path().canonicalize().unwrap().join("project");
        fs::create_dir_all(&project).unwrap();
        TrustedFolder::made_by_mia(&project)
    }

    pub fn private(&self) -> PathBuf {
        self.root.path().join("private")
    }

    pub fn try_open(&self, mode: Mode, setup: Setup) -> Result<Session, OpenError> {
        *self.hooks.lock().unwrap() = Hooks::Early(Vec::new());
        let (sender, updates) = mpsc::channel();
        let ears = Arc::new(Mutex::new(()));
        let open = ears.clone();
        let hand_on = move |update| {
            drop(open.lock());
            let _ = sender.send(update);
        };
        let terminal = OnceCell::new();
        let start = |command: Command| {
            let started = Terminal::spawn(&command, Size::default(), Palette::dark())?;
            Ok(terminal.get_or_init(|| Arc::new(started)).clone())
        };
        let view = match mode {
            Mode::Chat => View::Chat,
            Mode::Terminal => View::Terminal(&start),
        };
        let connection = self
            .agent
            .open(&self.cli, setup, view, Box::new(hand_on))?
            .into();
        self.hooks.lock().unwrap().connect(&connection);
        Ok(Session {
            connection: Some(connection),
            updates,
            ears,
            terminal: terminal.into_inner(),
        })
    }

    pub fn open(&self, setup: Setup) -> Session {
        self.open_in(Mode::Chat, setup)
    }

    pub fn open_in(&self, mode: Mode, setup: Setup) -> Session {
        let mut session = self.try_open(mode, setup).expect("the agent starts");
        session.until(|update| *update == Update::Signal(Signal::Ready));
        session
    }

    /// The next of mia's own tools that the agent calls.
    pub fn called(&self) -> (Call, Responder<ToolResult>) {
        self.calls
            .recv_timeout(PATIENCE)
            .expect("the agent calls a tool of mia's")
    }

    /// Kills the agent's program, without giving it time for anything.
    pub fn kill_agent(&self) {
        kill_all_in(&self.folder);
    }
}

type Report = (HookInput, Responder<HookOutput>);

/// The way from the agent's hooks to its connection.
enum Hooks {
    /// What they said before there was a connection.
    Early(Vec<Report>),
    Connected(Weak<dyn Connection>),
}

impl Hooks {
    fn pass_on(&mut self, input: HookInput, responder: Responder<HookOutput>) {
        match self {
            Self::Early(reports) => reports.push((input, responder)),
            Self::Connected(connection) => {
                if let Some(connection) = connection.upgrade() {
                    connection.hook(input, responder);
                }
            }
        }
    }

    fn connect(&mut self, connection: &Arc<dyn Connection>) {
        let next = Self::Connected(Arc::downgrade(connection));
        if let Self::Early(reports) = std::mem::replace(self, next) {
            for (input, responder) in reports {
                connection.hook(input, responder);
            }
        }
    }
}

/// A running agent.
pub struct Session {
    connection: Option<Arc<dyn Connection>>,
    updates: Receiver<Update>,
    ears: Arc<Mutex<()>>,
    terminal: Option<Arc<Terminal>>,
}

impl Session {
    pub fn agent(&self) -> &dyn Connection {
        &**self.connection.as_ref().expect("it is open")
    }

    pub fn say(&self, text: &str) -> InputId {
        self.send(text, Author::User)
    }

    pub fn send(&self, text: &str, author: Author) -> InputId {
        let id = Uuid::new_v4().into();
        self.agent().send(Input::new(id, text.into(), author));
        id
    }

    /// The user has the shell run this.
    pub fn run(&self, line: &str) -> InputId {
        let id = Uuid::new_v4().into();
        self.agent().send(Input {
            for_shell: true,
            ..Input::new(id, line.into(), Author::User)
        });
        id
    }

    /// The user shows a picture and says something about it, or nothing.
    pub fn show(&self, picture: &Path, text: &str, abilities: &Capabilities) {
        let input = Input {
            pictures: vec![picture.into()],
            ..Input::new(Uuid::new_v4().into(), text.into(), Author::User)
        };
        self.agent().send(match abilities.takes_pictures {
            true => input,
            false => input.with_paths(),
        });
    }

    /// Until this is dropped, mia gets no further than the next update, as if all that the agent
    /// says were still on its way.
    pub fn delay_updates(&self) -> MutexGuard<'_, ()> {
        self.ears.lock().unwrap()
    }

    /// The terminal on which the agent shows its own interface.
    pub fn terminal(&self) -> &Terminal {
        self.terminal.as_ref().expect("the agent has a terminal")
    }

    /// The user types this into the agent's own interface, sees it there and presses Enter. That
    /// interface can learn a moment later than mia that a turn is over, and refuses commands until
    /// then.
    #[track_caller]
    pub fn enter(&self, text: &str) {
        let state = || self.terminal().status().map(|status| status.state);
        wait_until(|| state() != Some(State::Working));
        let before = self.terminal().screen().text();
        self.terminal().paste(text);
        wait_until(|| self.terminal().screen().text() != before);
        // Nobody is faster than this, and some programs take what is for a paste.
        thread::sleep(Duration::from_millis(100));
        self.press(Key::Enter);
    }

    pub fn press(&self, key: Key) {
        self.terminal().press(&key.into());
    }

    /// Waits until these words are on the screen.
    #[track_caller]
    pub fn sees(&self, words: &str) {
        wait_until(|| self.terminal().screen().text().contains(words));
    }

    /// Presses the key until the agent reacts, because it can miss keys that come faster than
    /// any person is. Some agents hold a dialog back until no key has been pressed for a second.
    /// Returns everything up to that.
    #[track_caller]
    pub fn insist(&mut self, key: Key, has_reacted: impl Fn(&Update) -> bool) -> Vec<Update> {
        let end = Instant::now() + PATIENCE;
        let mut updates = Vec::new();
        while Instant::now() < end {
            self.press(key);
            let again = Instant::now() + Duration::from_millis(1500);
            let left = || again.saturating_duration_since(Instant::now());
            while let Ok(update) = self.updates.recv_timeout(left()) {
                updates.push(update);
                if updates.last().is_some_and(&has_reacted) {
                    return updates;
                }
            }
        }
        panic!(
            "the agent does not react to {key:?}\n{}",
            self.terminal().screen().text()
        );
    }

    /// Hangs up, and waits for the last update.
    pub fn close(mut self) -> Vec<Update> {
        self.connection = None;
        self.until(|update| *update == Update::Signal(Signal::Exited))
    }

    /// Everything up to and including the first update of this kind.
    #[track_caller]
    pub fn until(&mut self, is_last: impl Fn(&Update) -> bool) -> Vec<Update> {
        let end = Instant::now() + PATIENCE;
        let mut updates = Vec::new();
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.updates.recv_timeout(left) {
                Ok(update) => updates.push(update),
                Err(error) => {
                    let screen = self
                        .terminal
                        .as_ref()
                        .map(|terminal| terminal.screen().text());
                    let screen = screen.unwrap_or_default();
                    panic!("{error}, after {updates:#?}\n{screen}");
                }
            }
            if is_last(&updates[updates.len() - 1]) {
                return updates;
            }
        }
    }

    /// Everything until the agent is idle again.
    #[track_caller]
    pub fn turn(&mut self) -> Vec<Update> {
        self.until(|update| matches!(update, Update::Signal(Signal::Ended(_))))
    }

    /// Everything until the agent asks the user, and what it asks.
    #[track_caller]
    pub fn asks(&mut self) -> (Vec<Update>, Inquiry) {
        let mut updates = self.until(|update| matches!(update, Update::Asking(_)));
        let Some(Update::Asking(inquiry)) = updates.pop() else {
            unreachable!("that is what was waited for");
        };
        (updates, inquiry)
    }
}

/// Waits for something that no update tells.
#[track_caller]
pub fn wait_until(is_so: impl Fn() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !is_so() {
        assert!(Instant::now() < end, "it did not happen");
        thread::sleep(Duration::from_millis(20));
    }
}

/// What goes into the transcript.
pub fn entries(updates: &[Update]) -> Vec<Entry> {
    let entry = |update: &Update| match update {
        Update::Entry(entry) => Some(entry.clone()),
        _ => None,
    };
    updates.iter().filter_map(entry).collect()
}

/// The steps, each time the agent has named them.
pub fn steps(updates: &[Update]) -> Vec<Vec<(&str, StepState)>> {
    let named = updates.iter().filter_map(|update| match update {
        Update::Steps(steps) => Some(steps.iter().map(|step| (step.text.as_str(), step.state))),
        _ => None,
    });
    named.map(Iterator::collect).collect()
}

pub fn signals(updates: &[Update]) -> Vec<Signal> {
    let signal = |update: &Update| match update {
        Update::Signal(signal) => Some(signal.clone()),
        _ => None,
    };
    updates.iter().filter_map(signal).collect()
}

/// How the last turn ended, for the transcript and as a signal.
#[track_caller]
pub fn outcome(updates: &[Update]) -> Outcome {
    let Some(Signal::Ended(signaled)) = signals(updates).pop() else {
        panic!("the turn is not over: {updates:#?}");
    };
    let Some(Entry::Ended { outcome, .. }) = entries(updates).pop() else {
        panic!("the transcript does not say how it ended: {updates:#?}");
    };
    assert_eq!(outcome, signaled);
    outcome
}

pub fn text(text: &str) -> Entry {
    Entry::Passage(Passage::Text(text.into()))
}

/// Where in the updates the agent took this input.
pub fn taken(updates: &[Update], id: InputId) -> Option<usize> {
    updates
        .iter()
        .position(|update| *update == Update::Taken(id))
}

/// Whether the model was told this, by anyone.
pub fn mentions(request: &mock_api::Request, words: &str) -> bool {
    request.mentions(words)
}
