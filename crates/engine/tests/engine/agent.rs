//! An agent whose part is played by the test.

#[cfg(windows)]
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    io::{self, BufRead as _, BufReader, Write as _},
    mem,
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use mia_agents::{Agent, Cli, Connection, Input, OpenError, Settings, Setup, Updates, View};
use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentId, AgentTile, Capabilities, Crash, Entry, InquiryId, Mode, ModelSpec, Notice, Outcome,
    Passage, PermissionMode, Profile, Response, Signal, TileColor, Update, Version,
};
use mia_terminal::{Command, Terminal};
use serde_json::{Value, json};

/// Far more than anything here takes, even on a busy machine.
pub const PATIENCE: Duration = Duration::from_secs(60);

pub const SCRIPTED: &str = "scripted";
/// Has only a Chat mode.
pub const OTHER: &str = "other";
/// Takes new settings on its terminal, too.
pub const SUPPLE: &str = "supple";

/// What the engine sees: an agent that can do everything and is installed.
pub struct ScriptedAgent {
    pub id: &'static str,
    stage: Sender<Actor>,
    next: Arc<Mutex<Next>>,
    door: Arc<Mutex<()>>,
}

/// The test's side of all scripted agents.
pub struct Stage {
    actors: Receiver<Actor>,
    next: Arc<Mutex<Next>>,
    door: Arc<Mutex<()>>,
}

/// What goes wrong when a program is started the next time.
#[derive(Default)]
struct Next {
    failure: Option<OpenError>,
    /// Runs on the terminal in place of an agent, and ends without ever having been ready.
    script: Option<&'static str>,
    /// How long it takes after it was ready until there is a way to talk to it.
    delay: Duration,
}

/// One running program of a scripted agent. It follows the rules that every adapter does, but
/// says only what the test has it say.
pub struct Actor {
    pub agent: &'static str,
    /// The variables it was given beside mia's own.
    pub environment: Vec<(String, String)>,
    pub setup: Setup,
    pub mode: Mode,
    updates: Arc<Updates>,
    asked: Receiver<Asked>,
}

/// What the engine wants of an agent.
#[derive(Debug, PartialEq)]
pub enum Asked {
    Send(Input),
    Interrupt,
    Answer(InquiryId, Response),
    Change(Settings),
    Hook(HookInput),
    HangUp,
}

struct Line {
    asked: Sender<Asked>,
    updates: Arc<Updates>,
    terminal: Option<Arc<Terminal>>,
}

pub fn agents() -> (Vec<Box<dyn Agent>>, Stage) {
    let (stage, actors) = mpsc::channel();
    let next = Arc::<Mutex<Next>>::default();
    let door = Arc::new(Mutex::new(()));
    let agent = |id| -> Box<dyn Agent> {
        Box::new(ScriptedAgent {
            id,
            stage: stage.clone(),
            next: next.clone(),
            door: door.clone(),
        })
    };
    let agents = vec![agent(SCRIPTED), agent(OTHER), agent(SUPPLE)];
    let stage = Stage { actors, next, door };
    (agents, stage)
}

impl Agent for ScriptedAgent {
    fn profile(&self) -> Profile {
        let capabilities = Capabilities {
            permissions: vec![
                PermissionMode::Ask,
                PermissionMode::AcceptEdits,
                PermissionMode::FullAccess,
            ],
            keeps_drafts: true,
            takes_settings: true,
            reports_usage: true,
            has_tools: true,
            takes_pictures: true,
            marks_files: false,
            runs_commands: true,
        };
        Profile {
            id: AgentId(self.id.into()),
            name: self.id.into(),
            tile: AgentTile {
                letter: 'S',
                color: TileColor::Sky,
            },
            // It is never run, but asked for its version.
            program: "git".into(),
            needs: Some(Version(1, 0, 0)),
            guide: Some("https://example.com/scripted".into()),
            terminal: (self.id != OTHER).then(|| Capabilities {
                keeps_drafts: false,
                takes_pictures: false,
                runs_commands: false,
                takes_settings: self.id == SUPPLE,
                ..capabilities.clone()
            }),
            chat: Some(capabilities),
        }
    }

    fn models(&self, _: &Cli, _: &Path) -> Result<Vec<ModelSpec>, OpenError> {
        Ok(vec![ModelSpec {
            id: "large".into(),
            name: "Large".into(),
            context_window: None,
            output_limit: None,
            options: None,
        }])
    }

    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError> {
        while self.door.try_lock().is_err() {
            if setup.leash.cancel.is_canceled() {
                return Err(OpenError::Crashed(Crash::default()));
            }
            thread::sleep(Duration::from_millis(1));
        }
        let Next {
            failure,
            script,
            delay,
        } = mem::take(&mut *self.next.lock().unwrap());
        if let Some(failure) = failure {
            return Err(failure);
        }
        let (mode, terminal) = match view {
            View::Chat => (Mode::Chat, None),
            View::Terminal(start) => {
                let command = script.unwrap_or("sleep 600");
                let terminal = start(Command::new("sh").args(["-c", command]))?;
                (Mode::Terminal, Some(terminal))
            }
        };
        let updates = Arc::new(updates);
        if script.is_some() {
            if let Some(terminal) = &terminal {
                terminal.wait();
            }
            updates(Update::Signal(Signal::Exited));
        } else {
            updates(Update::Signal(Signal::Ready));
        }
        thread::sleep(delay);
        let (sender, asked) = mpsc::channel();
        let actor = Actor {
            agent: self.id,
            environment: cli.environment.clone(),
            setup,
            mode,
            updates: updates.clone(),
            asked,
        };
        let gone = |_| io::Error::other("the test is over");
        self.stage.send(actor).map_err(gone)?;
        Ok(Box::new(Line {
            asked: sender,
            updates,
            terminal,
        }))
    }
}

impl Line {
    fn pass(&self, asked: Asked) {
        if self.asked.send(asked) == Err(mpsc::SendError(Asked::HangUp)) {
            // The test no longer plays this part.
            (self.updates)(Update::Signal(Signal::Exited));
        }
    }
}

impl Connection for Line {
    fn send(&self, input: Input) {
        self.pass(Asked::Send(input));
    }

    fn interrupt(&self) {
        self.pass(Asked::Interrupt);
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        self.pass(Asked::Answer(inquiry.clone(), response));
    }

    fn change(&self, settings: Settings) {
        self.pass(Asked::Change(settings));
    }

    fn hook(&self, input: HookInput, _: Responder<HookOutput>) {
        self.pass(Asked::Hook(input));
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if let Some(terminal) = &self.terminal {
            terminal.stop(Duration::ZERO);
        }
        self.pass(Asked::HangUp);
    }
}

impl Stage {
    /// The next program that is started.
    #[track_caller]
    pub fn enter(&self) -> Actor {
        let actor = self.actors.recv_timeout(PATIENCE);
        actor.expect("an agent is started")
    }

    /// Whether no program was started up to now.
    pub fn is_empty(&self) -> bool {
        self.actors.try_recv().is_err()
    }

    /// As long as the door is closed, no program gets ready.
    pub fn close(&self) -> MutexGuard<'_, ()> {
        self.door.lock().unwrap()
    }

    /// Lets the next start of a program fail.
    pub fn fail_next(&self, error: OpenError) {
        self.next.lock().unwrap().failure = Some(error);
    }

    /// Lets some time go by before the next program that is ready can be talked to.
    pub fn delay_next(&self, delay: Duration) {
        self.next.lock().unwrap().delay = delay;
    }

    /// Lets the next program on a terminal run a script, and end before it is ready.
    pub fn run_next(&self, script: &'static str) {
        self.next.lock().unwrap().script = Some(script);
    }
}

impl Actor {
    #[track_caller]
    pub fn is_asked(&self) -> Asked {
        let asked = self.asked.recv_timeout(PATIENCE);
        asked.expect("the engine wants something of the agent")
    }

    /// Whether the engine wanted nothing else up to now.
    pub fn is_left_alone(&self) -> bool {
        self.asked.try_recv().is_err()
    }

    #[track_caller]
    pub fn is_sent(&self) -> Input {
        match self.is_asked() {
            Asked::Send(input) => input,
            other => panic!("this is no input: {other:?}"),
        }
    }

    /// Is sent something and begins with it.
    #[track_caller]
    pub fn begins(&self) -> String {
        let input = self.is_sent();
        self.takes(&input);
        input.text
    }

    pub fn takes(&self, input: &Input) {
        self.tell(Update::Signal(Signal::Working));
        self.tell(Update::Taken(input.id));
    }

    pub fn says(&self, text: &str) {
        let passage = Passage::Text(text.into());
        self.tell(Update::Entry(Entry::Passage(passage)));
    }

    pub fn ends(&self, outcome: Outcome) {
        let usage = None;
        self.tell(Update::Entry(Entry::Ended {
            outcome: outcome.clone(),
            usage,
        }));
        self.tell(Update::Signal(Signal::Ended(outcome)));
    }

    /// Does what it is sent, all in one turn.
    #[track_caller]
    pub fn does(&self) -> String {
        let text = self.begins();
        self.ends(Outcome::Completed);
        text
    }

    /// Waits until the engine hangs up, and ends as it is asked to.
    #[track_caller]
    pub fn leaves(self) {
        loop {
            if self.is_asked() == Asked::HangUp {
                return self.exits();
            }
        }
    }

    /// Dies in the middle of a turn.
    pub fn crashes(self, crash: Crash) {
        self.tell(Update::Entry(Entry::Notice(Notice::Crashed(crash))));
        self.tell(Update::Entry(Entry::Ended {
            outcome: Outcome::Interrupted,
            usage: None,
        }));
        self.exits();
    }

    /// Ends, whether it was asked to or not.
    pub fn exits(self) {
        self.tell(Update::Signal(Signal::Exited));
    }

    /// Calls one of mia's tools. An error is what the model reads.
    #[track_caller]
    pub fn calls(&self, tool: &str, arguments: Value) -> Result<String, String> {
        let result = self.is_answered(tool, arguments);
        let text = result["content"][0]["text"].as_str();
        let text = text.expect("the answer is a text").to_owned();
        if result["isError"] == true {
            Err(text)
        } else {
            Ok(text)
        }
    }

    /// Calls one of mia's tools, as the agent's MCP client does.
    #[track_caller]
    pub fn is_answered(&self, tool: &str, arguments: Value) -> Value {
        let [(_, socket), (_, token)] = &self.setup.mia.access;
        #[cfg(unix)]
        let mut stream = UnixStream::connect(socket).unwrap();
        #[cfg(windows)]
        let mut stream = {
            let addr = std::fs::read_to_string(socket).unwrap();
            TcpStream::connect(addr.trim()).unwrap()
        };
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let hello = json!({"token": token, "purpose": "Mcp"});
        let params = json!({"name": tool, "arguments": arguments});
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
        write!(stream, "{hello}\n{call}\n").unwrap();
        let mut lines = BufReader::new(stream).lines();
        let welcome = lines.next().expect("mia lets the agent in").unwrap();
        assert_eq!(welcome, "null");
        let answer = lines.next().expect("mia answers").unwrap();
        let mut answer: Value = serde_json::from_str(&answer).unwrap();
        if let Some(message) = answer["error"]["message"].as_str() {
            let content = json!([{"type": "text", "text": message}]);
            return json!({"content": content, "isError": true});
        }
        answer["result"].take()
    }

    pub fn tell(&self, update: Update) {
        (self.updates)(update);
    }
}
