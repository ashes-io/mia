//! What the tests of all adapters need: an agent among stand-ins for the rest of the world.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

use mia_agents::{
    Agent, Author, Cli, Connection, Input, Mia, OpenError, Settings, Setup, View, agents,
};
use mia_bridge::{Ask, Bridge, Request};
use mia_domain::{
    Entry, InputId, Inquiry, Outcome, Passage, PermissionMode, Role, Selection, Signal,
    TrustedFolder, Update,
};
use mock_api::{Message, MockApi};
use serde_json::Value;
use tempfile::TempDir;
use uuid::Uuid;

/// Far more than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(120);

/// What a model does with a tool: its name and the arguments.
type ToolUse = (&'static str, Value);

/// A CLI as its model and its configuration see it.
pub struct Subject {
    /// The agent's id.
    pub agent: &'static str,
    /// Writes the configuration into this home folder and returns the variables that make the
    /// CLI ask the server at this address. It should give up after one retry.
    pub prepare: fn(url: &str, home: &Path) -> Vec<(String, String)>,
    /// The call with which its model runs a shell command that this mode does not allow by itself.
    /// Some models have to say so, but only where it can be allowed.
    pub shell: fn(command: &str, permission: PermissionMode) -> ToolUse,
    /// The call with which its model creates a file.
    pub write: fn(file: &Path, content: &str) -> ToolUse,
    /// The call with which its model asks the user to pick one of these answers.
    pub question: Option<fn(question: &str, answers: &[&str]) -> ToolUse>,
    /// The name under which its model finds a tool of mia's.
    pub tool_of_mia: fn(name: &str) -> String,
    /// Two different choices.
    pub selections: [fn() -> Selection; 2],
    /// What a request says about the options of a selection.
    pub options: fn(&mock_api::Request) -> Value,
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
    requests: Receiver<Request>,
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
        let mut environment = (subject.prepare)(&mock.url(), &home);
        environment.push(("HOME".into(), home.to_str().unwrap().into()));
        let cli = Cli::find(&agent.profile(), None, environment).unwrap();
        let (sender, requests) = mpsc::channel();
        let bridge = Bridge::open(&root.path().join("run"), move |request| {
            let _ = sender.send(request);
        });
        Self {
            mock,
            agent,
            cli,
            home,
            folder,
            bridge: bridge.unwrap(),
            requests,
            root,
        }
    }

    /// A new conversation in which the agent has to ask before it does anything.
    pub fn setup(&self) -> Setup {
        let bot = Role::Home(Uuid::from_u128(1).into());
        Setup {
            folder: TrustedFolder::made_by_mia(&self.folder),
            private: self.private(),
            resume: None,
            settings: Settings::default(),
            instructions: String::new(),
            mia: Mia {
                program: env!("CARGO_BIN_EXE_mia").into(),
                access: self.bridge.grant(Uuid::from_u128(2).into(), bot),
            },
        }
    }

    pub fn private(&self) -> PathBuf {
        self.root.path().join("private")
    }

    pub fn try_open(&self, setup: Setup) -> Result<Session, OpenError> {
        let (sender, updates) = mpsc::channel();
        let hand_on = move |update| {
            let _ = sender.send(update);
        };
        let connection = self
            .agent
            .open(&self.cli, setup, View::Chat, Box::new(hand_on))?;
        Ok(Session {
            connection: Some(connection),
            updates,
        })
    }

    pub fn open(&self, setup: Setup) -> Session {
        let mut session = self.try_open(setup).expect("the agent starts");
        session.until(|update| *update == Update::Signal(Signal::Ready));
        session
    }

    /// The next thing the agent asks of mia itself.
    pub fn asked(&self) -> Ask {
        self.requests
            .recv_timeout(PATIENCE)
            .expect("the agent asks something of mia")
            .ask
    }

    /// Kills the agent's program, without giving it time for anything.
    pub fn kill_agent(&self) {
        let mut killed = 0;
        for process in fs::read_dir("/proc").unwrap().flatten() {
            let is_agent =
                fs::read_link(process.path().join("cwd")).is_ok_and(|folder| folder == self.folder);
            if is_agent {
                let id = process.file_name().into_string().unwrap();
                let mut kill = std::process::Command::new("kill");
                killed += i32::from(kill.args(["-9", &id]).status().unwrap().success());
            }
        }
        assert!(killed > 0, "no agent is running");
    }
}

/// A running agent.
pub struct Session {
    connection: Option<Box<dyn Connection>>,
    updates: Receiver<Update>,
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
        self.agent().send(Input {
            id,
            text: text.into(),
            author,
        });
        id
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
                Err(error) => panic!("{error}, after {updates:#?}"),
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
    request.messages.iter().any(|message| match message {
        Message::System(text)
        | Message::User(text)
        | Message::Assistant(text)
        | Message::Result(text) => text.contains(words),
        Message::Call { .. } => false,
    })
}
