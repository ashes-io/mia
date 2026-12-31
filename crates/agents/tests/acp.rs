//! Agents that speak the Agent Client Protocol, played by the tests. Expected messages come from
//! the documentation of the protocol.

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
    Agent, Author, Cli, Connection, Input, Leash, Mia, OpenError, Settings, Setup, Speaker, Tap,
    View, custom,
};
use mia_domain::{
    AgentId, Answer, ChangeKind, Choice, Context, CustomAgent, Decision, Effect, Entry, FileChange,
    Hunk, InputId, Inquiry, Line, Mode, Notice, OptionKind, OptionSpec, OptionValue, Outcome,
    Passage, PermissionMode, Response, Selection, Signal, Step, StepState, Subject, ToolCall,
    ToolEnd, ToolKind, TrustedFolder, Update,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

/// Far more than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

const MIA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mia.sh");

/// Connects its standard input and output with the test.
const SCRIPT: &str = r#"cat "$PIPES/says" & exec cat > "$PIPES/hears""#;

/// The agent's side of the conversation.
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
                let _ = sender.send(serde_json::from_str(&line).unwrap());
            }
        });
        Self {
            hears: messages,
            says: File::options().write(true).open(says).unwrap(),
        }
    }

    /// The next message from mia, which has to be of this method.
    #[track_caller]
    fn hears(&self, method: &str) -> Value {
        let message = self.hears.recv_timeout(PATIENCE);
        let message = message.unwrap_or_else(|error| panic!("no {method}: {error}"));
        assert_eq!(message["method"], method, "{message}");
        message
    }

    /// mia's answer to a request of the agent.
    #[track_caller]
    fn hears_answer(&self, id: &str) -> Value {
        let message = self.hears.recv_timeout(PATIENCE).expect("mia answers");
        assert_eq!(message["id"], id, "{message}");
        message
    }

    #[track_caller]
    fn hears_nothing(&self) {
        let message = self.hears.recv_timeout(Duration::from_millis(100));
        assert!(message.is_err(), "{message:?}");
    }

    fn says(&mut self, message: Value) {
        writeln!(self.says, "{message}").unwrap();
    }

    fn answers(&mut self, request: &Value, result: Value) {
        self.says(json!({"jsonrpc": "2.0", "id": request["id"], "result": result}));
    }

    fn refuses(&mut self, request: &Value, code: i32, message: &str) {
        let error = json!({"code": code, "message": message});
        self.says(json!({"jsonrpc": "2.0", "id": request["id"], "error": error}));
    }

    fn asks(&mut self, id: &str, method: &str, params: Value) {
        self.says(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    fn updates(&mut self, update: Value) {
        let params = json!({"sessionId": "s1", "update": update});
        self.says(json!({"jsonrpc": "2.0", "method": "session/update", "params": params}));
    }

    fn writes(&mut self, message: &str, text: &str) {
        self.updates(json!({
            "sessionUpdate": "agent_message_chunk",
            "messageId": message,
            "content": {"type": "text", "text": text},
        }));
    }

    /// Goes through the greeting with these capabilities and this new session.
    #[track_caller]
    fn is_opened(&mut self, capabilities: Value, mut session: Value) {
        let hello = self.hears("initialize");
        let introduction = json!({"protocolVersion": 1, "agentCapabilities": capabilities});
        self.answers(&hello, introduction);
        let new = self.hears("session/new");
        session["sessionId"] = json!("s1");
        self.answers(&new, session);
    }
}

/// An agent of the user's own on their machine.
struct Bench {
    agent: Box<dyn Agent>,
    cli: Cli,
    folder: TempDir,
}

impl Bench {
    fn new() -> Self {
        let agent = custom(CustomAgent {
            // A conversation is open only once, and here all have the same name.
            id: AgentId(Uuid::new_v4().to_string()),
            name: "Own".into(),
            program: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/agent.sh").into(),
            arguments: Vec::new(),
            mode: Mode::Chat,
        });
        let folder = tempfile::tempdir().unwrap();
        let pipes = ["hears", "says"].map(|name| folder.path().join(name));
        let made = Command::new("mkfifo").args(pipes).status().unwrap();
        assert!(made.success());
        let environment = vec![
            ("SCRIPT".into(), SCRIPT.into()),
            ("PIPES".into(), folder.path().to_str().unwrap().into()),
        ];
        let cli = Cli::find(&agent.profile(), None, environment).unwrap();
        Self { agent, cli, folder }
    }

    fn setup(&self) -> Setup {
        Setup {
            folder: TrustedFolder::made_by_mia(self.folder.path()),
            project: None,
            private: self.folder.path().into(),
            resume: None,
            settings: Settings::default(),
            instructions: String::new(),
            mia: Mia {
                program: MIA.into(),
                access: [("MIA_SOCKET", "/run/mia".into()), ("MIA_TOKEN", "t".into())],
            },
            leash: Leash::default(),
        }
    }

    /// Opens the agent while the test plays it.
    fn try_open<T>(
        &self,
        setup: Setup,
        play: impl FnOnce(&mut Peer) -> T,
    ) -> (Result<Session, OpenError>, T) {
        let (sender, updates) = mpsc::channel();
        let hand_on = move |update| {
            let _ = sender.send(update);
        };
        thread::scope(|scope| {
            let opening = scope.spawn(|| {
                self.agent
                    .open(&self.cli, setup, View::Chat, Box::new(hand_on))
            });
            let mut peer = Peer::start(self.folder.path());
            let played = play(&mut peer);
            let connection = opening.join().unwrap();
            let session = connection.map(|connection| Session {
                connection,
                updates,
                peer,
            });
            (session, played)
        })
    }

    /// Opens a new session with an agent that has nothing but what the protocol demands.
    fn open(&self) -> Session {
        self.open_with(self.setup(), json!({}))
    }

    /// Opens this new session.
    fn open_with(&self, setup: Setup, session: Value) -> Session {
        let (opened, ()) = self.try_open(setup, |peer| peer.is_opened(json!({}), session));
        opened.unwrap()
    }
}

struct Session {
    connection: Box<dyn Connection>,
    updates: Receiver<Update>,
    peer: Peer,
}

impl Session {
    fn say(&self, text: &str) -> InputId {
        let id = Uuid::new_v4().into();
        self.connection
            .send(Input::new(id, text.into(), Author::User));
        id
    }

    /// The parts of the prompt that arrives when the user shows this file.
    #[track_caller]
    fn show(&mut self, text: &str, picture: &Path) -> Value {
        self.connection.send(Input {
            pictures: vec![picture.into()],
            ..Input::new(Uuid::new_v4().into(), text.into(), Author::User)
        });
        self.peer.hears("session/prompt")["params"]["prompt"].take()
    }

    /// Says something, and returns the request with which it reaches the agent.
    #[track_caller]
    fn prompt(&mut self) -> Value {
        self.say("Go");
        self.until(|update| matches!(update, Update::Taken(_)));
        self.peer.hears("session/prompt")
    }

    /// Everything up to and including the first update of this kind.
    #[track_caller]
    fn until(&mut self, is_last: impl Fn(&Update) -> bool) -> Vec<Update> {
        let mut updates = Vec::new();
        loop {
            match self.updates.recv_timeout(PATIENCE) {
                Ok(update) => updates.push(update),
                Err(error) => panic!("{error}, after {updates:#?}"),
            }
            if is_last(&updates[updates.len() - 1]) {
                return updates;
            }
        }
    }

    /// The agent ends its turn. Returns everything until then.
    #[track_caller]
    fn end(&mut self, prompt: &Value) -> Vec<Update> {
        self.peer.answers(prompt, json!({"stopReason": "end_turn"}));
        self.until(|update| matches!(update, Update::Signal(Signal::Ended(_))))
    }

    #[track_caller]
    fn asks(&mut self) -> Inquiry {
        match self
            .until(|update| matches!(update, Update::Asking(_)))
            .pop()
        {
            Some(Update::Asking(inquiry)) => inquiry,
            _ => unreachable!("that is what was waited for"),
        }
    }
}

fn entries(updates: &[Update]) -> Vec<Entry> {
    let entry = |update: &Update| match update {
        Update::Entry(entry) => Some(entry.clone()),
        _ => None,
    };
    updates.iter().filter_map(entry).collect()
}

fn text(text: &str) -> Entry {
    Entry::Passage(Passage::Text(text.into()))
}

fn ended(outcome: Outcome) -> Entry {
    Entry::Ended {
        outcome,
        usage: None,
    }
}

fn remark(words: &str) -> Entry {
    Entry::Notice(Notice::Remark(words.into()))
}

fn failed(reason: &str) -> Outcome {
    Outcome::Failed {
        reason: reason.into(),
        retry_at: None,
    }
}

#[test]
fn a_picture_goes_to_an_agent_that_takes_it_and_its_path_to_any_other() {
    let bench = Bench::new();
    let file = bench.folder.path().join("cat.png");
    fs::write(&file, b"\x89PNG\r\n\x1a\n and so on").unwrap();
    let takes = json!({"promptCapabilities": {"image": true}});
    let (session, ()) = bench.try_open(bench.setup(), |peer| peer.is_opened(takes, json!({})));
    let image = json!({
        "type": "image",
        "mimeType": "image/png",
        "data": "iVBORw0KGgogYW5kIHNvIG9u",
    });
    let words = json!({"type": "text", "text": "What is this?"});
    let mut session = session.unwrap();
    assert_eq!(session.show("What is this?", &file), json!([words, image]));

    let bench = Bench::new();
    let words = format!("What is this?\n{}", file.display());
    let shown = bench.open().show("What is this?", &file);
    assert_eq!(shown, json!([{"type": "text", "text": words}]));
}

#[test]
fn a_conversation_begins_with_a_greeting() {
    let bench = Bench::new();
    let (session, (hello, new)) = bench.try_open(bench.setup(), |peer| {
        let hello = peer.hears("initialize");
        peer.answers(&hello, json!({"protocolVersion": 1}));
        let new = peer.hears("session/new");
        peer.answers(&new, json!({"sessionId": "s1"}));
        (hello, new)
    });

    assert_eq!(hello["jsonrpc"], "2.0");
    assert_eq!(hello["params"]["protocolVersion"], 1);
    assert_eq!(hello["params"]["clientInfo"]["name"], "mia");
    // The agent reads and writes files and runs commands itself.
    let capabilities = json!({
        "elicitation": {"form": {}},
        "session": {"configOptions": {"boolean": {}}, "notices": {}, "compaction": {}},
    });
    assert_eq!(hello["params"]["clientCapabilities"], capabilities);
    let server = json!({
        "name": "mia",
        "command": MIA,
        "args": ["mcp"],
        "env": [
            {"name": "MIA_SOCKET", "value": "/run/mia"},
            {"name": "MIA_TOKEN", "value": "t"},
        ],
    });
    let expected = json!({"cwd": bench.folder.path(), "mcpServers": [server]});
    assert_eq!(new["params"], expected);

    let mut session = session.unwrap();
    session.until(|update| *update == Update::Signal(Signal::Ready));
    let id = session.say("Say hello");
    let prompt = session.peer.hears("session/prompt");
    let words = json!([{"type": "text", "text": "Say hello"}]);
    assert_eq!(
        prompt["params"],
        json!({"sessionId": "s1", "prompt": words})
    );
    let mut updates = vec![Update::Signal(Signal::Working), Update::Taken(id)];
    assert_eq!(
        session.until(|update| *update == Update::Taken(id)),
        updates
    );

    let thought = json!({"type": "text", "text": "Hm."});
    session
        .peer
        .updates(json!({"sessionUpdate": "agent_thought_chunk", "content": thought}));
    session.peer.writes("m1", "Hello ");
    session.peer.writes("m1", "there.");
    session.peer.writes("m2", "\n\n");
    session.peer.writes("m2", "\nMore.");
    session
        .peer
        .updates(json!({"sessionUpdate": "usage_update", "used": 7, "size": 10}));
    updates = session.end(&prompt);
    let expected = [
        Entry::Passage(Passage::Reasoning("Hm.".into())),
        text("Hello there."),
        text("More."),
        ended(Outcome::Completed),
    ];
    assert_eq!(entries(&updates), expected);
    let context = Context {
        model: String::new(),
        used: 7,
        window: Some(10),
    };
    assert!(updates.contains(&Update::Context(context)));
}

#[test]
fn whoever_listens_in_hears_both_sides_but_not_what_lets_an_agent_use_mia() {
    let bench = Bench::new();
    let mut setup = bench.setup();
    setup.leash.tap = Tap::open();
    setup.mia.access[1].1 = "QZQZ".into();
    let tap = setup.leash.tap.clone();
    let (session, new) = bench.try_open(setup, |peer| {
        let hello = peer.hears("initialize");
        peer.answers(&hello, json!({"protocolVersion": 1}));
        let new = peer.hears("session/new");
        peer.answers(&new, json!({"sessionId": "s1"}));
        new
    });
    session.unwrap().say("Good morning");
    assert!(new.to_string().contains("QZQZ"), "{new}");

    let said = tap.since(0);
    let sides: Vec<_> = said.iter().map(|it| it.from).collect();
    let (mia, agent) = (Speaker::Mia, Speaker::Agent);
    assert_eq!(sides, [mia, agent, mia, agent, mia]);
    assert!(said[2].text.contains("session/new"), "{said:?}");
    assert!(said[3].text.contains("s1"), "{said:?}");
    assert!(said[4].text.contains("Good morning"), "{said:?}");
    assert!(!format!("{said:?}").contains("QZQZ"), "{said:?}");
}

#[test]
fn what_is_said_during_a_turn_waits_for_its_end() {
    let mut session = Bench::new().open();
    let first = session.prompt();
    let second = session.say("And this");
    session.peer.hears_nothing();
    session.end(&first);
    let updates = session.until(|update| matches!(update, Update::Taken(_)));
    assert_eq!(updates.last(), Some(&Update::Taken(second)));
    let prompt = session.peer.hears("session/prompt");
    assert_eq!(prompt["params"]["prompt"][0]["text"], "And this");
}

#[test]
fn a_turn_says_why_it_did_not_go_to_its_end() {
    let mut session = Bench::new().open();
    let mut turn = |answer: &dyn Fn(&mut Peer, &Value)| {
        let prompt = session.prompt();
        answer(&mut session.peer, &prompt);
        let updates = session.until(|it| matches!(it, Update::Signal(Signal::Ended(_))));
        match entries(&updates).pop() {
            Some(Entry::Ended { outcome, .. }) => outcome,
            other => panic!("{other:?}"),
        }
    };
    for (reason, outcome) in [
        ("max_tokens", failed("max tokens")),
        ("max_turn_requests", failed("max turn requests")),
        ("refusal", failed("refusal")),
        ("cancelled", Outcome::Interrupted),
    ] {
        let stopped = json!({"stopReason": reason});
        assert_eq!(
            turn(&|peer, prompt| peer.answers(prompt, stopped.clone())),
            outcome
        );
    }
    let down = failed("The server is down");
    let refused = |code| {
        move |peer: &mut Peer, prompt: &Value| peer.refuses(prompt, code, "The server is down")
    };
    assert_eq!(turn(&refused(-32603)), down);
    assert_eq!(turn(&refused(-32800)), Outcome::Interrupted);
}

#[test]
fn a_tool_is_followed_from_update_to_update() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    let peer = &mut session.peer;
    peer.updates(json!({
        "sessionUpdate": "tool_call",
        "toolCallId": "t1",
        "title": "Running the tests",
        "kind": "execute",
        "status": "pending",
        "rawInput": {"command": "cargo test"},
    }));
    let output =
        |text: &str| json!([{"type": "content", "content": {"type": "text", "text": text}}]);
    for (status, text) in [
        ("in_progress", "1 passed\r\n"),
        ("failed", "1 passed\r\n1 failed\r\n"),
    ] {
        peer.updates(json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "t1",
            "status": status,
            "content": output(text),
        }));
    }
    // It is over.
    let late = json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "title": "Late"});
    peer.updates(late);
    let updates = session.end(&prompt);

    let call = ToolCall {
        id: "t1".into(),
        kind: ToolKind::Run,
        title: "Running the tests".into(),
        input: "command: cargo test".into(),
        changes: Vec::new(),
    };
    let running = |update: &Update| match update {
        Update::Running(running) => Some(running.clone()),
        _ => None,
    };
    let running: Vec<_> = updates.iter().filter_map(running).collect();
    assert!(
        running.iter().all(|running| running.call == call),
        "{running:#?}"
    );
    let outputs: Vec<_> = running.iter().map(|running| &*running.output).collect();
    assert_eq!(outputs, ["", "1 passed"]);
    let over = Entry::Tool {
        call,
        end: ToolEnd::Failed,
        output: "1 passed\n1 failed".into(),
    };
    assert_eq!(entries(&updates), [over, ended(Outcome::Completed)]);
}

#[test]
fn changes_of_files_are_shown_as_such() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    let diff = |old: Value, new: &str| json!({"type": "diff", "path": "/a.txt", "oldText": old, "newText": new});
    for (id, kind, diff) in [
        ("new", "edit", diff(Value::Null, "one\n")),
        ("edit", "edit", diff(json!("one\n"), "two\n")),
        ("delete", "delete", diff(json!("two\n"), "")),
    ] {
        session.peer.updates(json!({
            "sessionUpdate": "tool_call",
            "toolCallId": id,
            "title": id,
            "kind": kind,
            "status": "completed",
            "content": [diff],
        }));
    }
    let updates = session.end(&prompt);

    let changes: Vec<_> = entries(&updates)
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Tool { call, output, .. } => Some((call.kind, call.changes, output)),
            _ => None,
        })
        .collect();
    let added = |text: &str| Line::Added(text.into());
    let removed = |text: &str| Line::Removed(text.into());
    let expected = [
        (ChangeKind::Created, None, vec![added("one")]),
        (
            ChangeKind::Edited,
            Some((1, 1)),
            vec![removed("one"), added("two")],
        ),
        (ChangeKind::Deleted, Some((1, 1)), vec![removed("two")]),
    ]
    .map(|(kind, start, lines)| {
        let change = FileChange {
            path: "/a.txt".into(),
            kind,
            hunks: vec![Hunk { start, lines }],
        };
        (ToolKind::Edit, vec![change], String::new())
    });
    assert_eq!(changes, expected);
}

/// An agent that asks whether it may run something, and offers these answers.
fn asks_for_permission(peer: &mut Peer, id: &str, kinds: &[&str]) {
    let options: Vec<_> = kinds
        .iter()
        .map(|kind| json!({"optionId": format!("{kind}-id"), "name": format!("{kind} it"), "kind": kind}))
        .collect();
    let call = json!({"toolCallId": "t1", "title": "ls", "kind": "execute"});
    let params = json!({"sessionId": "s1", "toolCall": call, "options": options});
    peer.asks(id, "session/request_permission", params);
}

#[test]
fn the_answers_that_an_agent_offers_are_those_it_gets() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    let kinds = ["allow_once", "allow_always", "reject_once", "reject_always"];
    asks_for_permission(&mut session.peer, "r1", &kinds);
    let inquiry = session.asks();
    let Subject::Tool {
        call, approvals, ..
    } = &inquiry.subject
    else {
        panic!("{inquiry:#?}");
    };
    assert_eq!((&*call.id, &*call.title), ("t1", "ls"));
    let approvals: Vec<_> = approvals
        .iter()
        .map(|it| (&*it.id, it.effect, it.scope.as_deref()))
        .collect();
    let expected = [
        ("allow_once-id", Effect::AllowOnce, None),
        (
            "allow_always-id",
            Effect::AllowForSession,
            Some("allow_always it"),
        ),
        ("reject_once-id", Effect::Deny, None),
        ("reject_always-id", Effect::Deny, Some("reject_always it")),
    ];
    assert_eq!(approvals, expected);

    session
        .connection
        .answer(&inquiry.id, Response::Answers(Vec::new()));
    session
        .connection
        .answer(&inquiry.id, Response::Approval("no-such-option".into()));
    session.peer.hears_nothing();

    let answer = Response::Approval("reject_always-id".into());
    session.connection.answer(&inquiry.id, answer);
    let outcome = json!({"outcome": "selected", "optionId": "reject_always-id"});
    assert_eq!(
        session.peer.hears_answer("r1")["result"]["outcome"],
        outcome
    );
    let update =
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "failed"});
    session.peer.updates(update);
    let updates = session.end(&prompt);
    let denied = |entry: &Entry| {
        matches!(
            entry,
            Entry::Tool {
                end: ToolEnd::Denied,
                ..
            }
        )
    };
    assert!(entries(&updates).iter().any(denied), "{updates:#?}");
}

#[test]
fn full_access_is_given_without_asking_the_user() {
    let bench = Bench::new();
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open_with(setup, json!({}));
    let prompt = session.prompt();
    for (id, kinds, chosen) in [
        (
            "r1",
            vec!["reject_once", "allow_always", "allow_once"],
            "allow_once-id",
        ),
        ("r2", vec!["allow_always", "reject_once"], "allow_always-id"),
    ] {
        asks_for_permission(&mut session.peer, id, &kinds);
        let answer = session.peer.hears_answer(id);
        assert_eq!(answer["result"]["outcome"]["optionId"], chosen);
    }
    let updates = session.end(&prompt);
    let asked = |update: &Update| matches!(update, Update::Asking(_));
    assert!(!updates.iter().any(asked), "{updates:#?}");
}

#[test]
fn an_agent_can_take_a_question_back() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    asks_for_permission(&mut session.peer, "r1", &["allow_once"]);
    let inquiry = session.asks();
    let params = json!({"requestId": "r1"});
    session
        .peer
        .says(json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": params}));
    let withdrawn = Update::Withdrawn(inquiry.id.clone());
    session.until(|update| *update == withdrawn);
    assert_eq!(session.peer.hears_answer("r1")["error"]["code"], -32800);
    // It is too late now.
    let answer = Response::Approval("allow_once-id".into());
    session.connection.answer(&inquiry.id, answer);
    session.peer.hears_nothing();
    session.end(&prompt);
}

#[test]
fn an_interrupt_answers_what_the_agent_waits_for() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    asks_for_permission(&mut session.peer, "r1", &["allow_once"]);
    session.asks();
    session.say("Never mind");
    session.connection.interrupt();
    let cancel = session.peer.hears("session/cancel");
    assert_eq!(cancel["params"], json!({"sessionId": "s1"}));
    assert!(cancel.get("id").is_none());
    let canceled = json!({"outcome": {"outcome": "cancelled"}});
    assert_eq!(session.peer.hears_answer("r1")["result"], canceled);
    // This was on its way already.
    asks_for_permission(&mut session.peer, "r2", &["allow_once"]);
    assert_eq!(session.peer.hears_answer("r2")["result"], canceled);
    let stopped = json!({"stopReason": "cancelled"});
    session.peer.answers(&prompt, stopped);
    let updates = session.until(|it| matches!(it, Update::Signal(Signal::Ended(_))));
    assert_eq!(entries(&updates), [ended(Outcome::Interrupted)]);
    session.peer.hears_nothing();
}

#[test]
fn a_form_is_filled_in_with_the_answers() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    let ask = |peer: &mut Peer, id: &str, properties: Value| {
        peer.asks(
            id,
            "elicitation/create",
            json!({
                "sessionId": "s1",
                "mode": "form",
                "message": "How shall I go on?",
                "requestedSchema": {"type": "object", "properties": properties},
            }),
        );
    };
    ask(
        &mut session.peer,
        "r1",
        json!({
            "strategy": {"type": "string", "enum": ["careful", "bold"], "default": "bold"},
            "size": {"type": "string", "title": "Which size?", "oneOf": [
                {"const": "s", "title": "Small", "description": "Fits everywhere"},
                {"const": "l", "title": "Large"},
            ]},
            "colours": {"type": "array", "title": "Which colours?", "items": {"anyOf": [
                {"const": "r", "title": "Red"},
                {"const": "g", "title": "Green"},
                {"const": "b", "title": "Blue"},
            ]}},
            "count": {"type": "integer", "description": "How many?", "default": 2},
            "tests": {"type": "boolean", "title": "With tests?"},
            "name": {"type": "string"},
            "later": {"type": "_hologram", "title": "Of a later version"},
        }),
    );
    let inquiry = session.asks();
    let Subject::Decisions(decisions) = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    let answer = |text: &str, detail: Option<&str>, recommended| Answer {
        text: text.into(),
        detail: detail.map(Into::into),
        recommended,
    };
    let plain = |text| answer(text, None, false);
    let decision = |question: &str, answers, several| Decision {
        question: question.into(),
        answers,
        several,
        changes_of: None,
    };
    let expected = [
        decision(
            "How shall I go on?",
            vec![plain("careful"), answer("bold", None, true)],
            false,
        ),
        decision(
            "Which size?",
            vec![
                answer("Small", Some("Fits everywhere"), false),
                plain("Large"),
            ],
            false,
        ),
        decision(
            "Which colours?",
            vec![plain("Red"), plain("Green"), plain("Blue")],
            true,
        ),
        decision("How many?", vec![answer("2", None, true)], false),
        decision("With tests?", vec![plain("Yes"), plain("No")], false),
        decision("name", Vec::new(), false),
    ];
    assert_eq!(*decisions, expected);
    let answers = [
        vec!["careful"],
        vec!["Large"],
        vec!["Red", "Blue"],
        vec!["3"],
        vec!["Yes"],
        vec!["Ada"],
    ];
    let answers = answers.map(|answers| answers.into_iter().map(Into::into).collect());
    session
        .connection
        .answer(&inquiry.id, Response::Answers(answers.into()));
    let content = json!({"strategy": "careful", "size": "l", "colours": ["r", "b"], "count": 3, "tests": true, "name": "Ada"});
    let accepted = json!({"action": "accept", "content": content});
    assert_eq!(session.peer.hears_answer("r1")["result"], accepted);

    // Something else than what the agent takes for an answer is none.
    ask(
        &mut session.peer,
        "r2",
        json!({"tests": {"type": "boolean"}}),
    );
    let inquiry = session.asks();
    session
        .connection
        .answer(&inquiry.id, Response::Answers(Vec::new()));
    session.peer.hears_nothing();
    let answers = Response::Answers(vec![vec!["Perhaps".into()]]);
    session.connection.answer(&inquiry.id, answers);
    assert_eq!(
        session.peer.hears_answer("r2")["result"],
        json!({"action": "decline"})
    );

    ask(
        &mut session.peer,
        "r3",
        json!({"tests": {"type": "boolean"}}),
    );
    session.asks();
    session.connection.interrupt();
    session.peer.hears("session/cancel");
    assert_eq!(
        session.peer.hears_answer("r3")["result"],
        json!({"action": "cancel"})
    );
    session.end(&prompt);
}

#[test]
fn what_mia_does_not_support_is_refused() {
    let mut session = Bench::new().open();
    session.peer.asks(
        "r1",
        "fs/read_text_file",
        json!({"sessionId": "s1", "path": "/a.txt"}),
    );
    assert_eq!(session.peer.hears_answer("r1")["error"]["code"], -32601);
    // Nor does it say that it opens addresses.
    let url = json!({"sessionId": "s1", "mode": "url", "url": "https://example.com", "elicitationId": "e", "message": "Sign in"});
    session.peer.asks("r2", "elicitation/create", url);
    assert_eq!(session.peer.hears_answer("r2")["error"]["code"], -32602);
}

#[test]
fn news_about_the_session_go_into_the_transcript() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    for update in [
        json!({"sessionUpdate": "notice", "severity": "warning", "title": "The disk is full", "description": "Delete something."}),
        json!({"sessionUpdate": "compaction_update", "compactionId": "c1", "status": "in_progress"}),
        json!({"sessionUpdate": "compaction_update", "compactionId": "c1", "status": "completed"}),
        json!({"sessionUpdate": "compaction_update", "compactionId": "c2", "status": "failed", "error": "Too long"}),
        json!({"sessionUpdate": "of_a_later_version"}),
    ] {
        session.peer.updates(update);
    }
    let updates = session.end(&prompt);
    let expected = [
        remark("The disk is full\n\nDelete something."),
        Entry::Notice(Notice::Compacted),
        remark("Too long"),
        ended(Outcome::Completed),
    ];
    assert_eq!(entries(&updates), expected);
}

#[test]
fn the_steps_of_an_agent_are_those_it_named_last() {
    let mut session = Bench::new().open();
    let prompt = session.prompt();
    let plan = |entries: &[(&str, &str)]| {
        let entries = entries.iter();
        let entries = entries
            .map(|(text, status)| json!({"content": text, "priority": "high", "status": status}));
        json!({"sessionUpdate": "plan", "entries": entries.collect::<Vec<_>>()})
    };
    session
        .peer
        .updates(plan(&[("Read", "in_progress"), ("Write", "pending")]));
    for _ in 0..2 {
        session
            .peer
            .updates(plan(&[("Read", "completed"), ("Write", "in_progress")]));
    }
    let updates = session.end(&prompt);
    let steps = updates.iter().filter_map(|update| match update {
        Update::Steps(steps) => Some(steps.clone()),
        _ => None,
    });
    // What it says twice counts once.
    let step = |text: &str, state| Step {
        text: text.into(),
        state,
    };
    let expected = [
        vec![
            step("Read", StepState::Now),
            step("Write", StepState::Ahead),
        ],
        vec![step("Read", StepState::Done), step("Write", StepState::Now)],
    ];
    assert_eq!(steps.collect::<Vec<_>>(), expected);
}

/// The options of an agent with two models, of which only the large one can think.
fn options(model: &str, thinking: &str, fast: bool) -> Value {
    let value = |value: &str| json!({"value": value, "name": value.to_uppercase()});
    let mut options = vec![
        json!({
            "id": "llm",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": model,
            "options": [
                {"group": "a", "name": "A", "options": [value("small")]},
                {"group": "b", "name": "B", "options": [value("large")]},
            ],
        }),
        json!({"id": "fast", "name": "Fast", "type": "boolean", "currentValue": fast}),
        json!({"id": "new", "name": "New", "type": "_of_a_later_version"}),
    ];
    if model == "large" {
        options.push(json!({
            "id": "thinking",
            "name": "Thinking",
            "category": "thought_level",
            "type": "select",
            "currentValue": thinking,
            "options": [value("low"), value("high")],
        }));
    }
    json!({"configOptions": options})
}

#[test]
fn every_model_is_listed_with_its_own_options() {
    let bench = Bench::new();
    let folder = bench.folder.path();
    let models = thread::scope(|scope| {
        let asking = scope.spawn(|| bench.agent.models(&bench.cli, folder));
        let mut peer = Peer::start(folder);
        let capabilities = json!({"sessionCapabilities": {"delete": {}}});
        peer.is_opened(capabilities, options("large", "high", false));
        let change = peer.hears("session/set_config_option");
        let expected = json!({"configId": "llm", "value": "small", "sessionId": "s1"});
        assert_eq!(change["params"], expected);
        peer.answers(&change, options("small", "", false));
        // The user shall not find it among their own.
        let deletion = peer.hears("session/delete");
        assert_eq!(deletion["params"], json!({"sessionId": "s1"}));
        peer.answers(&deletion, json!({}));
        asking.join().unwrap().unwrap()
    });

    let fast = OptionSpec {
        id: "fast".into(),
        label: "Fast".into(),
        kind: OptionKind::Switch,
        default: Some(OptionValue::Switch(false)),
        sets_effort: false,
    };
    let choice = |value: &str| Choice {
        value: value.into(),
        label: value.to_uppercase(),
    };
    let thinking = OptionSpec {
        id: "thinking".into(),
        label: "Thinking".into(),
        kind: OptionKind::Choice(vec![choice("low"), choice("high")]),
        default: Some(OptionValue::Text("high".into())),
        sets_effort: true,
    };
    // The first is the one that is used if none is chosen.
    let expected = [
        ("large", "LARGE", vec![fast.clone(), thinking]),
        ("small", "SMALL", vec![fast]),
    ];
    let models = models.iter().map(|model| {
        let options = model.options.clone().unwrap();
        (&*model.id, &*model.name, options)
    });
    assert_eq!(models.collect::<Vec<_>>(), expected);
}

#[test]
fn unlisted_active_model_shared_names_and_single_choice_options_are_normalized() {
    let bench = Bench::new();
    let folder = bench.folder.path();
    let config_for = |active: &str, levels: &[&str]| {
        let offered = |v: &str, n: &str| json!({"value": v, "name": n});
        json!({
            "configOptions": [
                {
                    "id": "llm",
                    "name": "Model",
                    "category": "model",
                    "type": "select",
                    "currentValue": active,
                    "options": [
                        offered("alpha", "Shared"),
                        offered("beta", "Shared"),
                    ],
                },
                {
                    "id": "thinking",
                    "name": "Thinking",
                    "category": "thought_level",
                    "type": "select",
                    "currentValue": levels[0],
                    "options": levels.iter().map(|l| offered(l, l)).collect::<Vec<_>>(),
                }
            ]
        })
    };
    let models = thread::scope(|scope| {
        let asking = scope.spawn(|| bench.agent.models(&bench.cli, folder));
        let mut peer = Peer::start(folder);
        let capabilities = json!({"sessionCapabilities": {"delete": {}}});
        peer.is_opened(capabilities, config_for("gateway-default", &["none"]));
        let first = peer.hears("session/set_config_option");
        assert_eq!(first["params"]["value"], "alpha");
        peer.answers(&first, config_for("alpha", &["none"]));
        let second = peer.hears("session/set_config_option");
        assert_eq!(second["params"]["value"], "beta");
        peer.answers(&second, config_for("beta", &["low", "high"]));
        let deletion = peer.hears("session/delete");
        peer.answers(&deletion, json!({}));
        asking.join().unwrap().unwrap()
    });

    let summary: Vec<(&str, &str, Option<usize>)> = models
        .iter()
        .map(|m| {
            (
                m.id.as_str(),
                m.name.as_str(),
                m.options.as_ref().map(Vec::len),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("gateway-default", "gateway-default", None),
            ("alpha", "Shared (alpha)", Some(0)),
            ("beta", "Shared (beta)", Some(1)),
        ]
    );
}

fn selection(model: Option<&str>, options: &[(&str, OptionValue)]) -> Settings {
    let options = options
        .iter()
        .map(|(id, value)| ((*id).into(), value.clone()));
    Settings {
        selection: Selection {
            model: model.map(Into::into),
            options: options.collect(),
        },
        ..Settings::default()
    }
}

#[test]
fn the_agent_learns_what_was_chosen_before_it_is_told_anything() {
    let high = OptionValue::Text("high".into());
    let fast = OptionValue::Switch(true);
    let bench = Bench::new();
    let mut setup = bench.setup();
    setup.settings = selection(Some("large"), &[("fast", fast), ("thinking", high)]);
    let mut session = bench.open_with(setup, options("small", "", false));
    session.say("Hello");
    // One change after the other, because each may change what else there is to choose.
    let expect = |peer: &mut Peer, change: Value, answer: Value| {
        let request = peer.hears("session/set_config_option");
        let mut expected = change;
        expected["sessionId"] = json!("s1");
        assert_eq!(request["params"], expected);
        peer.hears_nothing();
        peer.answers(&request, answer);
    };
    let peer = &mut session.peer;
    expect(
        peer,
        json!({"configId": "llm", "value": "large"}),
        options("large", "low", false),
    );
    expect(
        peer,
        json!({"configId": "fast", "value": true, "type": "boolean"}),
        options("large", "low", true),
    );
    expect(
        peer,
        json!({"configId": "thinking", "value": "high"}),
        options("large", "high", true),
    );
    let prompt = peer.hears("session/prompt");
    assert_eq!(prompt["params"]["prompt"][0]["text"], "Hello");
    session.end(&prompt);

    // What is not chosen any more is as it was in the beginning, where that is possible.
    session.connection.change(selection(None, &[]));
    session.say("And now?");
    let peer = &mut session.peer;
    expect(
        peer,
        json!({"configId": "llm", "value": "small"}),
        options("small", "", true),
    );
    expect(
        peer,
        json!({"configId": "fast", "value": false, "type": "boolean"}),
        options("small", "", false),
    );
    let prompt = peer.hears("session/prompt");
    session.end(&prompt);
}

#[test]
fn a_choice_that_the_agent_refuses_holds_nothing_up() {
    let bench = Bench::new();
    let mut session = bench.open_with(bench.setup(), options("small", "", false));
    session.connection.change(selection(Some("huge"), &[]));
    session.say("Hello");
    let change = session.peer.hears("session/set_config_option");
    session
        .peer
        .refuses(&change, -32602, "There is no such model");
    let prompt = session.peer.hears("session/prompt");
    let updates = session.end(&prompt);
    assert_eq!(entries(&updates)[0], remark("There is no such model"));
}

#[test]
fn a_conversation_is_taken_up_in_the_way_the_agent_can() {
    let resume = json!({"sessionCapabilities": {"resume": {}}});
    let load = json!({"loadSession": true});
    let both = json!({"loadSession": true, "sessionCapabilities": {"resume": {}}});
    let failed = |peer: &mut Peer| {
        let request = peer.hears("session/resume");
        peer.refuses(&request, -32603, "Try the other way");
    };
    for (capabilities, method, is_second) in [
        (&resume, "session/resume", false),
        (&load, "session/load", false),
        (&both, "session/resume", false),
        (&both, "session/load", true),
    ] {
        let bench = Bench::new();
        let mut setup = bench.setup();
        setup.resume = Some("s1".into());
        let (session, ()) = bench.try_open(setup, |peer| {
            let hello = peer.hears("initialize");
            peer.answers(
                &hello,
                json!({"protocolVersion": 1, "agentCapabilities": capabilities}),
            );
            if is_second {
                failed(peer);
            }
            let request = peer.hears(method);
            assert_eq!(request["params"]["sessionId"], "s1");
            assert_eq!(request["params"]["cwd"], json!(bench.folder.path()));
            assert_eq!(request["params"]["mcpServers"][0]["name"], "mia");
            // mia knows this already.
            peer.writes("m0", "What was said before");
            peer.answers(&request, json!({}));
        });
        let mut session = session.unwrap();
        let prompt = session.prompt();
        assert_eq!(prompt["params"]["sessionId"], "s1");
        assert_eq!(entries(&session.end(&prompt)), [ended(Outcome::Completed)]);
    }
}

#[test]
fn a_conversation_that_is_gone_is_lost() {
    for can_load in [true, false] {
        let bench = Bench::new();
        let mut setup = bench.setup();
        setup.resume = Some("s1".into());
        let (session, ()) = bench.try_open(setup, |peer| {
            let hello = peer.hears("initialize");
            let capabilities = json!({"loadSession": can_load});
            peer.answers(
                &hello,
                json!({"protocolVersion": 1, "agentCapabilities": capabilities}),
            );
            if can_load {
                let request = peer.hears("session/load");
                peer.refuses(&request, -32002, "Session not found");
            }
        });
        let error = session.map(|_| ()).unwrap_err();
        assert!(matches!(error, OpenError::ConversationLost), "{error:?}");
    }
}

#[test]
fn a_conversation_has_a_name_if_it_can_be_taken_up_again() {
    for can_load in [true, false] {
        let bench = Bench::new();
        let (session, ()) = bench.try_open(bench.setup(), |peer| {
            peer.is_opened(json!({"loadSession": can_load}), json!({}));
        });
        let mut session = session.unwrap();
        let id = session.say("Hello");
        let mut updates = session.until(|update| *update == Update::Taken(id));
        let prompt = session.peer.hears("session/prompt");
        updates.extend(session.end(&prompt));
        let name = Update::NativeId("s1".into());
        assert_eq!(updates.contains(&name), can_load, "{updates:#?}");
    }
}

#[test]
fn an_agent_is_told_its_instructions_in_the_way_it_can() {
    let bench = Bench::new();
    let mut setup = bench.setup();
    setup.instructions = "You are Ada.".into();
    let (session, new) = bench.try_open(setup.clone(), |peer| {
        let hello = peer.hears("initialize");
        let capabilities = json!({"sessionCapabilities": {"systemPrompt": {}}});
        peer.answers(
            &hello,
            json!({"protocolVersion": 1, "agentCapabilities": capabilities}),
        );
        let new = peer.hears("session/new");
        peer.answers(&new, json!({"sessionId": "s1"}));
        new
    });
    let words = |words: &[&str]| -> Vec<_> {
        words
            .iter()
            .map(|text| json!({"type": "text", "text": text}))
            .collect()
    };
    let expected = json!({"mode": "append", "content": words(&["You are Ada."])});
    assert_eq!(new["params"]["systemPrompt"], expected);
    let prompt = session.unwrap().prompt();
    assert_eq!(prompt["params"]["prompt"], json!(words(&["Go"])));

    let bench = Bench::new();
    let mut session = bench.open_with(setup, json!({}));
    let prompt = session.prompt();
    assert_eq!(
        prompt["params"]["prompt"],
        json!(words(&["You are Ada.", "Go"]))
    );
    session.end(&prompt);
    let prompt = session.prompt();
    assert_eq!(prompt["params"]["prompt"], json!(words(&["Go"])));
}

#[test]
fn an_agent_that_does_not_open_says_why() {
    let error = |play: &dyn Fn(&mut Peer)| {
        let bench = Bench::new();
        let (opened, ()) = bench.try_open(bench.setup(), play);
        opened.map(|_| ()).unwrap_err().to_string()
    };
    let error_of_new = error(&|peer| {
        let hello = peer.hears("initialize");
        peer.answers(&hello, json!({"protocolVersion": 1}));
        let new = peer.hears("session/new");
        peer.refuses(&new, -32000, "Authentication required");
    });
    assert_eq!(error_of_new, "Authentication required");

    let error = error(&|peer| {
        let hello = peer.hears("initialize");
        peer.answers(&hello, json!({"protocolVersion": 2}));
    });
    assert!(error.contains("version 2"), "{error}");
}
