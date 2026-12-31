//! OpenCode spoken to over loopback HTTP and Server-Sent Events, played by the tests.

use std::{
    cell::OnceCell,
    collections::HashMap,
    fs,
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use mia_agents::{
    Agent, Author, Cli, Connection, Input, Leash, Mia, OpenError, Settings, Setup, View, agents,
};
use mia_domain::{
    Choice, Dialog, Effect, Entry, InputId, Inquiry, InquiryId, Notice, OptionKind, OptionValue,
    Outcome, Passage, PermissionMode, Response, Selection, Signal, Subject, TrustedFolder, Update,
};
use mia_terminal::{Palette, Size, Terminal};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(30);
const PROGRAM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/agent.sh");
const MIA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mia.sh");

#[derive(Clone, Debug)]
struct Recorded {
    method: String,
    path: String,
    body: Value,
}

struct PeerState {
    catalog_models: Value,
    config: Value,
    default_model: Value,
    existing_sessions: HashMap<String, Value>,
    created_session_id: String,
    next_inbox: u64,
    sse_clients: Vec<TcpStream>,
    auth_seen: Vec<String>,
}

struct Peer {
    url: String,
    state: Arc<Mutex<PeerState>>,
    requests: Receiver<Recorded>,
    buffered: Mutex<Vec<Recorded>>,
}

impl Peer {
    fn start(session_id: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (req_tx, requests) = mpsc::channel();
        let mut existing = HashMap::new();
        existing.insert(session_id.to_owned(), json!({"data": {"id": session_id}}));
        let state = Arc::new(Mutex::new(PeerState {
            catalog_models: json!([
                {
                    "providerID": "openai",
                    "providerName": "OpenAI",
                    "id": "gpt-5",
                    "name": "Flagship",
                    "limit": {"context": 200_000, "output": 16_000},
                    "variants": ["none", "low", "high"],
                    "experimental": {"defaultVariant": "low"},
                },
                {
                    "providerID": "anthropic",
                    "providerName": "Anthropic",
                    "id": "claude-sonnet-4-6",
                    "name": "Flagship",
                    "limit": {"context": 180_000, "output": 8_000},
                    "variants": {"medium": {}, "high": {}},
                    "experimental": {"defaultVariant": "medium"},
                }
            ]),
            config: json!({
                "data": {
                    "model": {
                        "providerID": "anthropic",
                        "id": "claude-sonnet-4-6",
                        "variant": "high",
                    },
                    "mcp": {"servers": {"mia": {}, "docs": {}}},
                }
            }),
            default_model: json!({"data": {"providerID": "openai", "modelID": "gpt-5"}}),
            existing_sessions: existing,
            created_session_id: session_id.to_owned(),
            next_inbox: 0,
            sse_clients: Vec::new(),
            auth_seen: Vec::new(),
        }));
        let server_state = state.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = server_state.clone();
                let req_tx = req_tx.clone();
                thread::spawn(move || serve_connection(stream, state, req_tx));
            }
        });
        Self {
            url: format!("http://127.0.0.1:{}", addr.port()),
            state,
            requests,
            buffered: Mutex::new(Vec::new()),
        }
    }

    fn sse(&self, event: Value) {
        let frame = format!("data: {event}\n\n");
        let mut state = self.state.lock().unwrap();
        state
            .sse_clients
            .retain_mut(|stream| stream.write_all(frame.as_bytes()).is_ok());
    }

    fn wait_for_sse_client(&self) {
        let deadline = std::time::Instant::now() + PATIENCE;
        while self.state.lock().unwrap().sse_clients.is_empty() {
            assert!(std::time::Instant::now() < deadline, "no SSE client");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[track_caller]
    fn recv_matching(&self, mut predicate: impl FnMut(&Recorded) -> bool) -> Recorded {
        {
            let mut buffered = self.buffered.lock().unwrap();
            if let Some(index) = buffered.iter().position(&mut predicate) {
                return buffered.remove(index);
            }
        }
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match self.requests.recv_timeout(left) {
                Ok(req) if predicate(&req) => return req,
                Ok(other) => self.buffered.lock().unwrap().push(other),
                Err(err) => panic!("timed out waiting for HTTP request: {err}"),
            }
        }
    }

    fn drain_requests(&self) -> Vec<Recorded> {
        let mut all = std::mem::take(&mut *self.buffered.lock().unwrap());
        all.extend(self.requests.try_iter());
        all
    }
}

fn serve_connection(stream: TcpStream, state: Arc<Mutex<PeerState>>, req_tx: Sender<Recorded>) {
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut writer = writer;
    loop {
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
            return;
        }
        let parts: Vec<&str> = request_line.split_whitespace().collect();
        let [method, target, ..] = parts[..] else {
            return;
        };
        let (path, _query) = target.split_once('?').unwrap_or((target, ""));
        let mut content_length = 0usize;
        let mut auth = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    content_length = value.trim().parse().unwrap_or(0);
                } else if name.eq_ignore_ascii_case("authorization") {
                    auth = value.trim().to_owned();
                }
            }
        }
        let mut body_bytes = vec![0u8; content_length];
        if content_length > 0 && reader.read_exact(&mut body_bytes).is_err() {
            return;
        }
        let body = if body_bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body_bytes).unwrap_or(Value::Null)
        };

        if !auth.is_empty() {
            state.lock().unwrap().auth_seen.push(auth);
        }

        if method == "GET" && path == "/api/event" {
            let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n";
            if writer.write_all(headers.as_bytes()).is_ok() {
                let _ = writer.flush();
                state.lock().unwrap().sse_clients.push(writer);
            }
            return;
        }

        let (status, reply) = {
            let mut st = state.lock().unwrap();
            match (method, path) {
                ("GET", "/api/plugin") => (200, json!({"data": [{"id": "core"}]})),
                ("GET", "/api/model") => (200, json!({"data": st.catalog_models})),
                ("GET", "/api/config") => (200, st.config.clone()),
                ("GET", "/api/model/default") => (200, st.default_model.clone()),
                ("POST", "/api/session") => {
                    let id = st.created_session_id.clone();
                    st.existing_sessions
                        .insert(id.clone(), json!({"data": {"id": id}}));
                    (200, json!({"data": {"id": id}}))
                }
                ("GET", "/api/command") => (200, json!({"data": [{"name": "goal"}]})),
                // Nothing comes of this one.
                ("POST", _) if path.ends_with("/command") => (200, Value::Null),
                ("GET", "/api/session/active") => (200, json!({"data": {}})),
                ("GET", _) if path.starts_with("/api/session/") => {
                    let id = &path["/api/session/".len()..];
                    match st.existing_sessions.get(id).cloned() {
                        Some(found) => (200, found),
                        None => (404, json!({"error": {"message": "not found"}})),
                    }
                }
                ("POST", _) if path.ends_with("/model") && body["model"]["id"] == "missing" => {
                    (400, json!({"error": {"message": "no such model"}}))
                }
                ("POST", _) if path.ends_with("/prompt") && body["text"] == "too much" => {
                    (400, json!({"message": "The message is too long."}))
                }
                ("POST", _) if path.ends_with("/prompt") || path.ends_with("/synthetic") => {
                    st.next_inbox += 1;
                    let inbox_id = format!("inb_{}", st.next_inbox);
                    (200, json!({"data": {"inboxID": inbox_id}}))
                }
                _ => (200, json!({"ok": true})),
            }
        };
        let payload = reply.to_string();
        let response = format!(
            "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{payload}",
            payload.len()
        );
        if writer.write_all(response.as_bytes()).is_err() {
            return;
        }
        let _ = writer.flush();
        let _ = req_tx.send(Recorded {
            method: method.to_owned(),
            path: path.to_owned(),
            body,
        });
    }
}

fn opencode() -> Box<dyn Agent> {
    agents()
        .into_iter()
        .find(|agent| agent.profile().id.0 == "opencode")
        .expect("opencode is registered")
}

fn cli_for(peer_url: &str) -> Cli {
    let script = format!(
        r#"if [ "$1" = "serve" ]; then
            printf '{{"url":"%s"}}\n' '{peer_url}'
            exec sleep 60
        else
            printf '\033[?2004h\033]7501;state=idle\033\\'
            read -r _
        fi"#
    );
    Cli {
        program: PROGRAM.into(),
        version: opencode().profile().needs,
        environment: vec![("SCRIPT".into(), script)],
    }
}

struct Bench {
    agent: Box<dyn Agent>,
    cli: Cli,
    peer: Peer,
    folder: TempDir,
    session_id: String,
}

impl Bench {
    fn new() -> Self {
        let session_id = format!("ses_{}", Uuid::new_v4().simple());
        let peer = Peer::start(&session_id);
        let cli = cli_for(&peer.url);
        Self {
            agent: opencode(),
            cli,
            peer,
            folder: tempfile::tempdir().unwrap(),
            session_id,
        }
    }

    fn setup(&self) -> Setup {
        Setup {
            folder: TrustedFolder::made_by_mia(self.folder.path()),
            project: None,
            private: self.folder.path().join("private"),
            resume: None,
            settings: Settings {
                selection: Selection {
                    model: Some("openai/gpt-5".into()),
                    options: [("effort".into(), OptionValue::Text("off".into()))].into(),
                },
                permission: PermissionMode::Ask,
            },
            instructions: "Follow the rules.".into(),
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

    fn open_chat(&self, setup: Setup) -> (Box<dyn Connection>, Receiver<Update>) {
        let (tx, rx) = mpsc::channel();
        let conn = self
            .agent
            .open(
                &self.cli,
                setup,
                View::Chat,
                Box::new(move |u| {
                    let _ = tx.send(u);
                }),
            )
            .unwrap();
        self.peer.wait_for_sse_client();
        (conn, rx)
    }

    fn open_terminal(
        &self,
        setup: Setup,
    ) -> (Box<dyn Connection>, Receiver<Update>, Arc<Terminal>) {
        let (tx, rx) = mpsc::channel();
        let slot = OnceCell::new();
        let peer = &self.peer;
        let session_id = self.session_id.clone();
        let start = |command| {
            let terminal = Arc::new(Terminal::spawn(&command, Size::default(), Palette::dark())?);
            let _ = slot.set(terminal.clone());
            Ok(terminal)
        };
        // Push `mia_shown` shortly after the SSE stream connects so `follow_terminal` sees it.
        let sse_state = peer.state.clone();
        thread::spawn(move || {
            let deadline = std::time::Instant::now() + PATIENCE;
            while sse_state.lock().unwrap().sse_clients.is_empty() {
                if std::time::Instant::now() >= deadline {
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
            let event = json!({
                "payload": {
                    "type": "session.metadata.updated",
                    "properties": {
                        "sessionID": session_id,
                        "metadata": {"mia_shown": 1},
                    }
                }
            });
            let frame = format!("data: {event}\n\n");
            sse_state
                .lock()
                .unwrap()
                .sse_clients
                .retain_mut(|stream| stream.write_all(frame.as_bytes()).is_ok());
        });
        let conn = self
            .agent
            .open(
                &self.cli,
                setup,
                View::Terminal(&start),
                Box::new(move |u| {
                    let _ = tx.send(u);
                }),
            )
            .unwrap();
        (conn, rx, slot.into_inner().unwrap())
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

#[test]
fn models_are_listed_with_the_default_first_and_shared_names_told_apart() {
    let bench = Bench::new();
    let specs = bench.agent.models(&bench.cli, bench.folder.path()).unwrap();
    assert_eq!(specs.len(), 2);
    assert_eq!(specs[0].id, "anthropic/claude-sonnet-4-6");
    assert_eq!(specs[0].name, "Flagship (Anthropic)");
    assert_eq!(specs[0].context_window, Some(180_000));
    let effort = &specs[0].options.as_ref().unwrap()[0];
    assert_eq!(effort.default, Some(OptionValue::Text("high".into())));

    assert_eq!(specs[1].id, "openai/gpt-5");
    assert_eq!(specs[1].name, "Flagship (OpenAI)");
    let openai_effort = &specs[1].options.as_ref().unwrap()[0];
    assert_eq!(
        openai_effort.kind,
        OptionKind::Choice(vec![
            Choice {
                label: "off".into(),
                value: "off".into()
            },
            Choice {
                label: "low".into(),
                value: "low".into()
            },
            Choice {
                label: "high".into(),
                value: "high".into()
            },
        ])
    );

    // Every request carried Basic auth for `opencode:<password>`.
    let auths = bench.peer.state.lock().unwrap().auth_seen.clone();
    assert!(!auths.is_empty());
    let encoded = auths[0].strip_prefix("Basic ").unwrap();
    let decoded = String::from_utf8(BASE64_STANDARD.decode(encoded).unwrap()).unwrap();
    assert!(decoded.starts_with("opencode:"), "{decoded}");
}

#[test]
fn a_turn_streams_tools_and_answers_while_ignoring_invalid_approvals() {
    let bench = Bench::new();
    fs::create_dir_all(bench.folder.path().join("private")).unwrap();
    let (conn, updates) = bench.open_chat(bench.setup());
    until(&updates, |u| *u == Update::Signal(Signal::Ready));

    let sid = bench.session_id.clone();
    let input_id = Uuid::new_v4().into();
    let mut prompt = Input::new(input_id, "Fix it".into(), Author::User);
    prompt.pictures.push(PathBuf::from("/tmp/diagram.png"));
    conn.send(prompt);

    let posted = bench
        .peer
        .recv_matching(|r| r.method == "POST" && r.path.ends_with("/prompt"));
    assert_eq!(posted.body["text"], "Fix it");
    assert_eq!(posted.body["files"][0]["name"], "diagram.png");

    bench.peer.sse(json!({
        "type": "session.inbox.delivered",
        "data": {"sessionID": sid, "inboxID": "inb_1"}
    }));
    bench.peer.sse(json!({
        "type": "session.execution.started",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.text.delta",
        "data": {"sessionID": sid, "delta": "Checking..."}
    }));
    until(&updates, |u| {
        *u == Update::Writing(Passage::Text("Checking...".into()))
    });

    // Permission prompt arrives: unknown approval IDs and mismatched answer kinds do nothing.
    bench.peer.sse(json!({
        "type": "permission.asked",
        "data": {
            "sessionID": sid,
            "id": "perm_1",
            "toolCallID": "call_1",
            "action": "shell",
            "resources": ["cargo test"],
            "save": ["cargo *", "cargo *"],
        }
    }));
    let seen = until(&updates, |u| matches!(u, Update::Asking(_)));
    let Some(Update::Asking(Inquiry { id, subject })) = seen.last().cloned() else {
        panic!("{seen:#?}");
    };
    let Subject::Tool { approvals, .. } = subject else {
        panic!("{subject:#?}");
    };
    let for_session = approvals
        .iter()
        .find(|a| a.effect == Effect::AllowForSession)
        .unwrap();
    assert_eq!(for_session.scope.as_deref(), Some("cargo *"));

    bench.peer.drain_requests();
    conn.answer(&id, Response::Approval("not_an_option".into()));
    conn.answer(&id, Response::Answers(Vec::new()));
    thread::sleep(Duration::from_millis(40));
    assert!(bench.peer.drain_requests().is_empty());

    // Valid session-wide approval updates session permissions first, then replies `"once"`.
    conn.answer(&id, Response::Approval("session".into()));
    let patched = bench
        .peer
        .recv_matching(|r| r.method == "PATCH" && r.path == format!("/api/session/{sid}"));
    let rules = patched.body["permissions"].as_array().unwrap();
    assert!(
        rules.iter().any(|r| r["action"] == "shell"
            && r["resource"] == "cargo *"
            && r["effect"] == "allow"),
        "{rules:#?}"
    );
    let replied = bench
        .peer
        .recv_matching(|r| r.path.ends_with("/permission/perm_1/reply"));
    assert_eq!(replied.body["decision"], "once");

    // Question form with single-select and multi-select fields.
    bench.peer.sse(json!({
        "type": "form.created",
        "data": {
            "form": {
                "sessionID": sid,
                "id": "form_1",
                "fields": [
                    {
                        "key": "target",
                        "type": "select",
                        "title": "Target",
                        "options": [{"label": "Linux"}, {"label": "macOS"}]
                    },
                    {
                        "key": "checks",
                        "type": "multiselect",
                        "description": "Which checks?",
                        "options": [{"label": "fmt"}, {"label": "clippy"}]
                    }
                ]
            }
        }
    }));
    until(
        &updates,
        |u| matches!(u, Update::Asking(Inquiry { id: InquiryId(fid), .. }) if fid == "form_1"),
    );
    conn.answer(
        &InquiryId("form_1".into()),
        Response::Answers(vec![
            vec!["Linux".into()],
            vec!["fmt".into(), "clippy".into()],
        ]),
    );
    let form_reply = bench
        .peer
        .recv_matching(|r| r.path.ends_with("/form/form_1/reply"));
    assert_eq!(
        form_reply.body["answer"],
        json!({"target": "Linux", "checks": ["fmt", "clippy"]})
    );

    bench.peer.sse(json!({
        "type": "session.step.ended",
        "data": {
            "sessionID": sid,
            "tokens": {"input": 100, "output": 25, "cache": {"read": 10, "write": 5}}
        }
    }));
    bench.peer.sse(json!({
        "type": "session.execution.succeeded",
        "data": {"sessionID": sid}
    }));
    let finished = until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Completed))
    });
    assert!(finished.iter().any(|u| matches!(
        u,
        Update::Entry(Entry::Ended {
            outcome: Outcome::Completed,
            usage: Some(usage),
        }) if usage.input == 105 && usage.cached == 10 && usage.output == 25
    )));
}

/// Says this in a new conversation, and returns all that comes of it.
fn turn_after(words: &str) -> (InputId, Vec<Update>) {
    let bench = Bench::new();
    fs::create_dir_all(bench.folder.path().join("private")).unwrap();
    let (conn, updates) = bench.open_chat(bench.setup());
    until(&updates, |u| matches!(u, Update::Commands(_)));
    let id = Uuid::new_v4().into();
    conn.send(Input::new(id, words.into(), Author::User));
    let is_end = |u: &Update| matches!(u, Update::Signal(Signal::Ended(_)));
    (id, until(&updates, is_end))
}

fn ended(outcome: Outcome) -> [Update; 2] {
    let entry = Entry::Ended {
        outcome: outcome.clone(),
        usage: None,
    };
    [Update::Entry(entry), Update::Signal(Signal::Ended(outcome))]
}

#[test]
fn a_message_that_is_refused_ends_the_turn() {
    let (id, updates) = turn_after("too much");
    let begun = [Update::Signal(Signal::Working), Update::Taken(id)];
    let failed = Outcome::Failed {
        reason: "The message is too long.".into(),
        retry_at: None,
    };
    assert_eq!(updates, [begun, ended(failed)].concat());
}

#[test]
fn a_command_from_which_nothing_comes_is_over_at_once() {
    let (id, updates) = turn_after("/goal pause");
    let begun = [Update::Signal(Signal::Working), Update::Taken(id)];
    assert_eq!(updates, [begun, ended(Outcome::Completed)].concat());
}

#[test]
fn a_background_shell_keeps_the_turn_open_until_interrupted_and_purged() {
    let bench = Bench::new();
    fs::create_dir_all(bench.folder.path().join("private")).unwrap();
    let (conn, updates) = bench.open_chat(bench.setup());
    until(&updates, |u| *u == Update::Signal(Signal::Ready));

    let sid = bench.session_id.clone();
    conn.send(Input::new(
        Uuid::new_v4().into(),
        "Start job".into(),
        Author::User,
    ));
    bench
        .peer
        .recv_matching(|r| r.method == "POST" && r.path.ends_with("/prompt"));
    bench.peer.sse(json!({
        "type": "session.execution.started",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.tool.called",
        "data": {"sessionID": sid, "id": "call_bg", "tool": "shell", "input": {"command": "sleep 30"}}
    }));
    bench.peer.sse(json!({
        "type": "shell.created",
        "data": {"info": {"id": "sh_1", "metadata": {"sessionID": sid, "callID": "call_bg"}}}
    }));
    bench.peer.sse(json!({
        "type": "session.tool.success",
        "data": {"sessionID": sid, "id": "call_bg", "content": [], "metadata": {}}
    }));
    bench.peer.sse(json!({
        "type": "session.execution.succeeded",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.inbox.enqueued",
        "data": {
            "sessionID": sid,
            "inboxID": "inb_wake",
            "item": {
                "type": "synthetic",
                "payload": {"text": "<background-result id=\"sh_1\">\ndone\n</background-result>"}
            }
        }
    }));
    bench.peer.sse(json!({
        "type": "session.compacted",
        "data": {"sessionID": sid}
    }));
    until(&updates, |u| {
        *u == Update::Entry(Entry::Notice(Notice::Compacted))
    });

    // Enqueue another message that is not delivered yet, then interrupt.
    conn.send(Input::new(
        Uuid::new_v4().into(),
        "Queued".into(),
        Author::User,
    ));
    bench
        .peer
        .recv_matching(|r| r.method == "POST" && r.path.ends_with("/prompt"));
    // Give the worker thread a moment to record `inb_2` after reading the HTTP reply.
    thread::sleep(Duration::from_millis(20));
    conn.interrupt();

    bench
        .peer
        .recv_matching(|r| r.method == "DELETE" && r.path.ends_with("/inbox/inb_wake"));
    bench
        .peer
        .recv_matching(|r| r.method == "DELETE" && r.path.ends_with("/inbox/inb_2"));
    bench
        .peer
        .recv_matching(|r| r.method == "POST" && r.path == "/api/experimental/job/sh_1/cancel");
    bench
        .peer
        .recv_matching(|r| r.method == "POST" && r.path == format!("/api/session/{sid}/interrupt"));

    bench.peer.sse(json!({
        "type": "shell.exited",
        "data": {"id": "sh_1", "exit": 137, "status": "cancelled"}
    }));
    until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Interrupted))
    });

    // A late background-result for the cancelled shell is purged immediately.
    bench.peer.sse(json!({
        "type": "session.inbox.enqueued",
        "data": {
            "sessionID": sid,
            "inboxID": "inb_late",
            "item": {
                "type": "synthetic",
                "payload": {"text": "<background-result id=\"sh_1\">\nlate\n</background-result>"}
            }
        }
    }));
    bench
        .peer
        .recv_matching(|r| r.method == "DELETE" && r.path.ends_with("/inbox/inb_late"));
}

#[test]
fn a_background_shell_that_exits_before_its_wake_message_still_holds_the_turn_open() {
    let bench = Bench::new();
    fs::create_dir_all(bench.folder.path().join("private")).unwrap();
    let (conn, updates) = bench.open_chat(bench.setup());
    until(&updates, |u| *u == Update::Signal(Signal::Ready));

    let sid = bench.session_id.clone();
    conn.send(Input::new(
        Uuid::new_v4().into(),
        "Wait on job".into(),
        Author::User,
    ));
    bench
        .peer
        .recv_matching(|r| r.method == "POST" && r.path.ends_with("/prompt"));
    bench.peer.sse(json!({
        "type": "session.execution.started",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.tool.called",
        "data": {"sessionID": sid, "id": "call_bg", "tool": "shell", "input": {"command": "true"}}
    }));
    bench.peer.sse(json!({
        "type": "shell.created",
        "data": {"info": {"id": "sh_fast", "metadata": {"sessionID": sid, "callID": "call_bg"}}}
    }));
    bench.peer.sse(json!({
        "type": "session.tool.success",
        "data": {"sessionID": sid, "id": "call_bg", "content": [], "metadata": {}}
    }));

    // The background shell exits just before the running step finishes, and its synthetic wake-up
    // is enqueued right after `session.execution.succeeded`.
    bench.peer.sse(json!({
        "type": "shell.exited",
        "data": {"id": "sh_fast", "exit": 0, "status": "completed"}
    }));
    bench.peer.sse(json!({
        "type": "session.execution.succeeded",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.inbox.enqueued",
        "data": {
            "sessionID": sid,
            "inboxID": "inb_wake",
            "item": {
                "type": "synthetic",
                "payload": {"text": "<background-result id=\"sh_fast\">\nok\n</background-result>"}
            }
        }
    }));
    bench.peer.sse(json!({
        "type": "session.inbox.delivered",
        "data": {"sessionID": sid, "inboxID": "inb_wake"}
    }));
    bench.peer.sse(json!({
        "type": "session.execution.started",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.text.delta",
        "data": {"sessionID": sid, "delta": "It is over."}
    }));
    bench.peer.sse(json!({
        "type": "session.execution.succeeded",
        "data": {"sessionID": sid}
    }));

    let seen = until(&updates, |u| {
        *u == Update::Writing(Passage::Text("It is over.".into()))
    });
    assert!(
        !seen
            .iter()
            .any(|u| matches!(u, Update::Signal(Signal::Ended(_)))),
        "turn ended before the background result woke the agent: {seen:#?}"
    );
    until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Completed))
    });
}

#[test]
fn switching_sessions_on_a_terminal_withdraws_inquiries_and_hears_the_new_session_at_once() {
    let bench = Bench::new();
    fs::create_dir_all(bench.folder.path().join("private")).unwrap();
    let (_conn, updates, _terminal) = bench.open_terminal(bench.setup());
    until(&updates, |u| *u == Update::Signal(Signal::Ready));

    let first = bench.session_id.clone();
    bench.peer.sse(json!({
        "type": "permission.asked",
        "data": {
            "sessionID": first,
            "id": "perm_old",
            "action": "shell",
            "resources": ["rm -rf tmp"],
            "save": [],
        }
    }));
    until(&updates, |u| {
        *u == Update::Signal(Signal::Asking(Dialog::Approval))
    });

    // The user switches to a fresh conversation in OpenCode's TUI, which immediately begins a turn.
    let second = format!("ses_{}", Uuid::new_v4().simple());
    bench.peer.sse(json!({
        "payload": {
            "type": "session.metadata.updated",
            "properties": {
                "sessionID": second,
                "metadata": {"mia_shown": 2},
            }
        }
    }));
    bench.peer.sse(json!({
        "type": "session.execution.started",
        "data": {"sessionID": second}
    }));

    let seen = until(&updates, |u| *u == Update::Signal(Signal::Working));
    assert!(
        seen.contains(&Update::Withdrawn(InquiryId("perm_old".into()))),
        "{seen:#?}"
    );
    assert!(
        seen.contains(&Update::NativeId(second.clone())),
        "{seen:#?}"
    );
    bench
        .peer
        .recv_matching(|r| r.method == "PATCH" && r.path == format!("/api/session/{second}"));
    bench.peer.recv_matching(|r| {
        r.method == "PUT"
            && r.path == format!("/api/experimental/session/{second}/instructions/entries/mia")
    });
}

#[test]
fn resuming_checks_the_session_and_changing_settings_reconfigures_it() {
    let bench = Bench::new();
    fs::create_dir_all(bench.folder.path().join("private")).unwrap();

    let mut lost = bench.setup();
    lost.resume = Some("ses_gone".into());
    let err = bench
        .agent
        .open(&bench.cli, lost, View::Chat, Box::new(|_| {}))
        .err();
    assert!(matches!(err, Some(OpenError::ConversationLost)), "{err:?}");

    let mut resumed = bench.setup();
    resumed.resume = Some(bench.session_id.clone());
    let (conn, updates) = bench.open_chat(resumed);
    until(&updates, |u| *u == Update::Signal(Signal::Ready));

    conn.change(Settings {
        selection: Selection {
            model: Some("openai/missing".into()),
            options: Default::default(),
        },
        permission: PermissionMode::FullAccess,
    });
    let patched = bench.peer.recv_matching(|r| {
        r.method == "PATCH"
            && r.path == format!("/api/session/{}", bench.session_id)
            && r.body["permissions"][0]["effect"] == "allow"
    });
    assert_eq!(patched.body["permissions"].as_array().unwrap().len(), 1);
    until(&updates, |u| {
        *u == Update::Entry(Entry::Notice(Notice::Remark("no such model".into())))
    });
}

#[test]
fn layered_config_documents_set_the_default_model_effort_and_user_mcp_tools() {
    let bench = Bench::new();
    {
        let mut st = bench.peer.state.lock().unwrap();
        st.catalog_models = json!([
            {
                "providerID": "openai",
                "providerName": "OpenAI",
                "id": "gpt-5",
                "name": "GPT-5",
                "limit": {"context": 200_000, "output": 16_000},
                "variants": ["low", "high"],
            },
            {
                "providerID": "custom",
                "providerName": "Custom",
                "id": "flash:1017",
                "name": "Flash 1017",
                "limit": {"context": 500_000, "output": 128_000},
                "variants": ["low", "medium", "high", "max"],
            }
        ]);
        st.config = json!([
            {
                "type": "document",
                "path": "/home/user/.config/opencode/opencode.json",
                "info": {
                    "model": {
                        "providerID": "custom",
                        "model": "flash:1017",
                        "variant": "high",
                    },
                    "mcp": {"servers": {"docs": {}}},
                },
            },
            {
                "type": "directory",
                "path": "/home/user/.config/opencode",
            },
            {
                "type": "document",
                "info": {
                    "update": "disable",
                    "mcp": {"servers": {"mia": {}}},
                },
            }
        ]);
    }

    let specs = bench.agent.models(&bench.cli, bench.folder.path()).unwrap();
    assert_eq!(specs[0].id, "custom/flash:1017");
    let effort = &specs[0].options.as_ref().unwrap()[0];
    assert_eq!(effort.default, Some(OptionValue::Text("high".into())));

    fs::create_dir_all(bench.folder.path().join("private")).unwrap();
    let mut setup = bench.setup();
    setup.settings.selection = Selection::default();
    let (_conn, updates) = bench.open_chat(setup);
    until(&updates, |u| *u == Update::Signal(Signal::Ready));

    let sid = bench.session_id.clone();
    let chosen = bench
        .peer
        .recv_matching(|r| r.method == "POST" && r.path == format!("/api/session/{sid}/model"));
    assert_eq!(
        chosen.body["model"],
        json!({"providerID": "custom", "id": "flash:1017", "variant": "high"})
    );

    bench.peer.sse(json!({
        "type": "session.execution.started",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.tool.called",
        "data": {"sessionID": sid, "id": "call_mcp", "tool": "docs_search", "input": {"query": "hooks"}}
    }));
    bench.peer.sse(json!({
        "type": "session.tool.success",
        "data": {"sessionID": sid, "id": "call_mcp", "content": [{"type": "text", "text": "found"}], "metadata": {}}
    }));
    bench.peer.sse(json!({
        "type": "session.execution.succeeded",
        "data": {"sessionID": sid}
    }));
    let finished = until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Completed))
    });
    assert!(
        finished.iter().any(|u| matches!(
            u,
            Update::Entry(Entry::Tool { call, .. }) if call.title == "docs: search"
        )),
        "{finished:#?}"
    );
}

#[test]
fn gateway_defaults_same_provider_collisions_and_rewritten_step_models_keep_their_window() {
    let bench = Bench::new();
    {
        let mut st = bench.peer.state.lock().unwrap();
        st.catalog_models = json!([
            {
                "providerID": "custom",
                "providerName": "Custom",
                "id": "flash-a",
                "name": "Flash",
                "limit": {"context": 500_000, "output": 64_000},
                "variants": ["medium"],
            },
            {
                "providerID": "custom",
                "providerName": "Custom",
                "id": "flash-b",
                "name": "Flash",
                "limit": {"context": 250_000, "output": 32_000},
                "variants": ["low", "high"],
            }
        ]);
        st.config = json!({
            "data": {
                "model": "custom/unlisted-default",
            }
        });
    }

    let specs = bench.agent.models(&bench.cli, bench.folder.path()).unwrap();
    let summary: Vec<(&str, &str, Option<usize>)> = specs
        .iter()
        .map(|s| {
            (
                s.id.as_str(),
                s.name.as_str(),
                s.options.as_ref().map(Vec::len),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("custom/unlisted-default", "custom/unlisted-default", None),
            ("custom/flash-a", "Flash (custom/flash-a)", Some(0)),
            ("custom/flash-b", "Flash (custom/flash-b)", Some(1)),
        ]
    );

    fs::create_dir_all(bench.folder.path().join("private")).unwrap();
    let mut setup = bench.setup();
    setup.settings.selection = Selection {
        model: Some("custom/flash-a".into()),
        options: Default::default(),
    };
    let (_conn, updates) = bench.open_chat(setup);
    until(&updates, |u| *u == Update::Signal(Signal::Ready));

    let sid = bench.session_id.clone();
    bench.peer.sse(json!({
        "type": "session.execution.started",
        "data": {"sessionID": sid}
    }));
    bench.peer.sse(json!({
        "type": "session.step.started",
        "data": {
            "sessionID": sid,
            "model": {"providerID": "custom", "id": "backend-flash-2026"},
        }
    }));
    bench.peer.sse(json!({
        "type": "session.step.ended",
        "data": {
            "sessionID": sid,
            "tokens": {"input": 300, "output": 50, "cache": {"read": 0, "write": 0}}
        }
    }));
    bench.peer.sse(json!({
        "type": "session.execution.succeeded",
        "data": {"sessionID": sid}
    }));

    let finished = until(&updates, |u| {
        *u == Update::Signal(Signal::Ended(Outcome::Completed))
    });
    assert!(
        finished.contains(&Update::Context(mia_domain::Context {
            model: "custom/backend-flash-2026".into(),
            used: 350,
            window: Some(500_000),
        })),
        "{finished:#?}"
    );
}
