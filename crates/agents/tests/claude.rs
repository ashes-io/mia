//! Claude Code spoken to over JSON lines, played by the tests.

use std::{
    fs::{self, File},
    io::{BufRead as _, BufReader, Write as _},
    path::Path,
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use mia_agents::{
    Agent, Author, Cli, Connection, Input, Leash, Mia, Settings, Setup, View, agents,
};
use mia_domain::{Context, Outcome, PermissionMode, Selection, Signal, TrustedFolder, Update};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(30);
const PROGRAM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/agent.sh");
const MIA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mia.sh");
const SCRIPT: &str = r#"cat "$PIPES/says" & exec cat > "$PIPES/hears""#;

struct Peer {
    hears: Receiver<Value>,
    says: File,
}

impl Peer {
    fn start(folder: &Path) -> Self {
        let [hears, says] = ["hears", "says"].map(|name| folder.join(name));
        let (sender, messages) = mpsc::channel();
        thread::spawn(move || {
            let lines = BufReader::new(File::open(hears).unwrap()).lines();
            for line in lines.map_while(Result::ok) {
                if let Ok(parsed) = serde_json::from_str(&line) {
                    let _ = sender.send(parsed);
                }
            }
        });
        Self {
            hears: messages,
            says: File::options().write(true).open(says).unwrap(),
        }
    }

    #[track_caller]
    fn recv(&self) -> Value {
        self.hears.recv_timeout(PATIENCE).expect("mia sends a line")
    }

    fn say(&mut self, line: Value) {
        writeln!(self.says, "{line}").unwrap();
        self.says.flush().unwrap();
    }
}

fn claude() -> Box<dyn Agent> {
    agents()
        .into_iter()
        .find(|agent| agent.profile().id.0 == "claude")
        .expect("claude is registered")
}

fn make_pipes(folder: &Path) {
    for name in ["hears", "says"] {
        let status = Command::new("mkfifo")
            .arg(folder.join(name))
            .status()
            .unwrap();
        assert!(status.success());
    }
}

fn cli_with(pipes: &Path) -> Cli {
    Cli {
        program: PROGRAM.into(),
        version: claude().profile().needs,
        environment: vec![
            ("SCRIPT".into(), SCRIPT.into()),
            ("PIPES".into(), pipes.to_str().unwrap().into()),
        ],
    }
}

fn setup(folder: &TempDir) -> Setup {
    Setup {
        folder: TrustedFolder::made_by_mia(folder.path()),
        project: None,
        private: folder.path().join("private"),
        resume: None,
        settings: Settings {
            selection: Selection::default(),
            permission: PermissionMode::Ask,
        },
        instructions: String::new(),
        mia: Mia {
            program: MIA.into(),
            access: [
                ("MIA_SOCKET", "/run/mia".into()),
                ("MIA_TOKEN", "tok".into()),
            ],
        },
        leash: Leash::default(),
    }
}

#[track_caller]
fn until(updates: &Receiver<Update>, mut done: impl FnMut(&Update) -> bool) -> Vec<Update> {
    let mut seen = Vec::new();
    loop {
        match updates.recv_timeout(PATIENCE) {
            Ok(update) => {
                let finished = done(&update);
                seen.push(update);
                if finished {
                    return seen;
                }
            }
            Err(err) => panic!("timed out waiting for update: {err}, after {seen:#?}"),
        }
    }
}

fn open_chat(folder: &TempDir) -> (Box<dyn Connection>, Peer, Receiver<Update>) {
    let pipes = folder.path().join("pipes");
    fs::create_dir_all(&pipes).unwrap();
    make_pipes(&pipes);
    let cli = cli_with(&pipes);
    let setup = setup(folder);
    let (tx, rx) = mpsc::channel();
    let handle = thread::spawn(move || Peer::start(&pipes));
    let agent = claude();
    let open = thread::spawn(move || {
        agent
            .open(
                &cli,
                setup,
                View::Chat,
                Box::new(move |u| {
                    let _ = tx.send(u);
                }),
            )
            .unwrap()
    });
    let mut peer = handle.join().unwrap();
    let greeting = peer.recv();
    assert_eq!(greeting["request"]["subtype"], "initialize");
    peer.say(json!({
        "type": "control_response",
        "response": {
            "request_id": greeting["request_id"],
            "response": {"models": []},
        }
    }));
    let conn = open.join().unwrap();
    until(&rx, |u| *u == Update::Signal(Signal::Ready));
    (conn, peer, rx)
}

#[test]
fn context_keeps_the_sessions_model_and_window_when_a_server_answers_under_another_name() {
    let folder = tempfile::tempdir().unwrap();
    let (conn, mut peer, updates) = open_chat(&folder);

    conn.send(Input::new(
        Uuid::new_v4().into(),
        "Hello".into(),
        Author::User,
    ));
    let sent = peer.recv();
    assert_eq!(sent["type"], "user");

    peer.say(json!({
        "type": "system",
        "subtype": "init",
        "session_id": "00000000-0000-0000-0000-000000000001",
        "model": "custom-flash:1017",
    }));
    peer.say(json!({
        "type": "system",
        "subtype": "session_state_changed",
        "state": "running",
    }));
    peer.say(json!({
        "type": "stream_event",
        "parent_tool_use_id": null,
        "event": {
            "type": "message_start",
            "message": {
                "model": "backend-flash",
                "content": [],
                "usage": {
                    "input_tokens": 120,
                    "cache_creation_input_tokens": 0,
                    "cache_read_input_tokens": 30,
                    "output_tokens": 1,
                },
            },
        },
    }));
    peer.say(json!({
        "type": "stream_event",
        "parent_tool_use_id": null,
        "event": {
            "type": "message_delta",
            "usage": {"output_tokens": 25},
        },
    }));
    peer.say(json!({
        "type": "result",
        "is_error": false,
        "usage": {
            "input_tokens": 120,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 30,
            "output_tokens": 25,
        },
        "modelUsage": {
            "custom-flash:1017": {
                "inputTokens": 120,
                "outputTokens": 25,
                "cacheReadInputTokens": 30,
                "cacheCreationInputTokens": 0,
                "contextWindow": 1_000_000,
            }
        },
    }));
    peer.say(json!({
        "type": "system",
        "subtype": "session_state_changed",
        "state": "idle",
    }));

    let seen = until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Completed))
    });
    let last_context = seen
        .iter()
        .rev()
        .find_map(|u| match u {
            Update::Context(ctx) => Some(ctx.clone()),
            _ => None,
        })
        .expect("context reported");
    assert_eq!(
        last_context,
        Context {
            model: "custom-flash:1017".into(),
            used: 175,
            window: Some(1_000_000),
        }
    );

    // When Claude Code falls back to another model mid-turn, the fallback model and its window win.
    conn.send(Input::new(
        Uuid::new_v4().into(),
        "Again".into(),
        Author::User,
    ));
    let _ = peer.recv();
    peer.say(json!({
        "type": "system",
        "subtype": "init",
        "session_id": "00000000-0000-0000-0000-000000000001",
        "model": "custom-flash:1017",
    }));
    peer.say(json!({
        "type": "system",
        "subtype": "session_state_changed",
        "state": "running",
    }));
    peer.say(json!({
        "type": "system",
        "subtype": "model_refusal_fallback",
        "content": "Fell back to fallback-model.",
    }));
    peer.say(json!({
        "type": "stream_event",
        "parent_tool_use_id": null,
        "event": {
            "type": "message_start",
            "message": {
                "model": "fallback-model",
                "content": [],
                "usage": {
                    "input_tokens": 200,
                    "cache_creation_input_tokens": 0,
                    "cache_read_input_tokens": 0,
                    "output_tokens": 1,
                },
            },
        },
    }));
    peer.say(json!({
        "type": "stream_event",
        "parent_tool_use_id": null,
        "event": {
            "type": "message_delta",
            "usage": {"output_tokens": 40},
        },
    }));
    peer.say(json!({
        "type": "result",
        "is_error": false,
        "usage": {
            "input_tokens": 200,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 0,
            "output_tokens": 40,
        },
        "modelUsage": {
            "custom-flash:1017": {
                "inputTokens": 120,
                "outputTokens": 25,
                "cacheReadInputTokens": 30,
                "cacheCreationInputTokens": 0,
                "contextWindow": 1_000_000,
            },
            "fallback-model": {
                "inputTokens": 200,
                "outputTokens": 40,
                "cacheReadInputTokens": 0,
                "cacheCreationInputTokens": 0,
                "contextWindow": 200_000,
            }
        },
    }));
    peer.say(json!({
        "type": "system",
        "subtype": "session_state_changed",
        "state": "idle",
    }));

    let seen = until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Completed))
    });
    let fallback_context = seen
        .iter()
        .rev()
        .find_map(|u| match u {
            Update::Context(ctx) => Some(ctx.clone()),
            _ => None,
        })
        .expect("context reported");
    assert_eq!(
        fallback_context,
        Context {
            model: "fallback-model".into(),
            used: 240,
            window: Some(200_000),
        }
    );

    // When a gateway also keys multi-turn modelUsage under the rewritten reply model name,
    // the session model still resolves its context window.
    conn.send(Input::new(
        Uuid::new_v4().into(),
        "Third".into(),
        Author::User,
    ));
    let _ = peer.recv();
    peer.say(json!({
        "type": "system",
        "subtype": "init",
        "session_id": "00000000-0000-0000-0000-000000000001",
        "model": "custom-pro",
    }));
    peer.say(json!({
        "type": "system",
        "subtype": "session_state_changed",
        "state": "running",
    }));
    peer.say(json!({
        "type": "stream_event",
        "parent_tool_use_id": null,
        "event": {
            "type": "message_start",
            "message": {
                "model": "backend-pro",
                "content": [],
                "usage": {
                    "input_tokens": 300,
                    "cache_creation_input_tokens": 0,
                    "cache_read_input_tokens": 0,
                    "output_tokens": 1,
                },
            },
        },
    }));
    peer.say(json!({
        "type": "stream_event",
        "parent_tool_use_id": null,
        "event": {
            "type": "message_delta",
            "usage": {"output_tokens": 50},
        },
    }));
    peer.say(json!({
        "type": "result",
        "is_error": false,
        "usage": {
            "input_tokens": 300,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 0,
            "output_tokens": 50,
        },
        "modelUsage": {
            "custom-flash:1017": {
                "inputTokens": 120,
                "outputTokens": 25,
                "cacheReadInputTokens": 30,
                "cacheCreationInputTokens": 0,
                "contextWindow": 1_000_000,
            },
            "fallback-model": {
                "inputTokens": 200,
                "outputTokens": 40,
                "cacheReadInputTokens": 0,
                "cacheCreationInputTokens": 0,
                "contextWindow": 200_000,
            },
            "backend-pro": {
                "inputTokens": 300,
                "outputTokens": 50,
                "cacheReadInputTokens": 0,
                "cacheCreationInputTokens": 0,
                "contextWindow": 500_000,
            }
        },
    }));
    peer.say(json!({
        "type": "system",
        "subtype": "session_state_changed",
        "state": "idle",
    }));

    let seen = until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Completed))
    });
    let third_context = seen
        .iter()
        .rev()
        .find_map(|u| match u {
            Update::Context(ctx) => Some(ctx.clone()),
            _ => None,
        })
        .expect("context reported");
    assert_eq!(
        third_context,
        Context {
            model: "custom-pro".into(),
            used: 350,
            window: Some(500_000),
        }
    );
}

#[test]
fn models_leave_out_the_default_entry_and_tell_shared_names_apart() {
    let folder = tempfile::tempdir().unwrap();
    let pipes = folder.path().join("pipes");
    fs::create_dir_all(&pipes).unwrap();
    make_pipes(&pipes);
    let cli = cli_with(&pipes);

    let handle = thread::spawn(move || {
        let mut peer = Peer::start(&pipes);
        let greeting = peer.recv();
        assert_eq!(greeting["request"]["subtype"], "initialize");
        peer.say(json!({
            "type": "control_response",
            "response": {
                "request_id": greeting["request_id"],
                "response": {
                    "models": [
                        {
                            "value": "default",
                            "displayName": "Default (recommended)",
                            "supportedEffortLevels": ["low", "high"],
                        },
                        {
                            "value": "opus",
                            "displayName": "Opus",
                            "supportedEffortLevels": ["low", "high"],
                        },
                        {
                            "value": "sonnet",
                            "displayName": "custom-flash:1017",
                            "supportedEffortLevels": ["low", "high"],
                        },
                        {
                            "value": "haiku",
                            "displayName": "custom-flash:1017",
                            "supportedEffortLevels": ["low", "high"],
                        },
                        {
                            "value": "custom-flash:1017",
                            "displayName": "custom-flash:1017",
                            "supportedEffortLevels": ["medium"],
                        }
                    ]
                }
            }
        }));
    });

    let specs = claude().models(&cli, folder.path()).unwrap();
    handle.join().unwrap();

    let pairs: Vec<(&str, &str)> = specs
        .iter()
        .map(|spec| (spec.id.as_str(), spec.name.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("opus", "Opus"),
            ("sonnet", "custom-flash:1017 (sonnet)"),
            ("haiku", "custom-flash:1017 (haiku)"),
            ("custom-flash:1017", "custom-flash:1017"),
        ]
    );
    assert_eq!(specs[0].options.as_ref().map(Vec::len), Some(1));
    assert_eq!(specs[3].options.as_ref().map(Vec::len), Some(0));
}
