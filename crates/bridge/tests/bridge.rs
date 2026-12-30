//! Agents and debuggers talking to Mia over Unix sockets through `mia_bridge`'s stream entry points.

#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    env, fs,
    io::{BufRead as _, BufReader, Read, Write as _},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitCode, Stdio},
    sync::mpsc::{self, Receiver},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use mia_bridge::{
    Ask, Bridge, Button, Call, DebugCall, DebugQuestion, Debugging, Gone, HookOutput, InMission,
    MiaCall, PageCall, Request, Spot, Surface, ToolResult, WindowCall, debug_with, hook_with,
    mcp_with,
};
use mia_domain::{Role, SessionId, Space};
use serde_json::{Value, json};
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(15);

type Access = [(&'static str, String); 2];

struct TempFolder(PathBuf);

impl TempFolder {
    fn new() -> Self {
        let path = env::temp_dir().join(format!("mia-bridge-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Harness {
    bridge: Bridge,
    requests: Receiver<Request>,
    _folder: TempFolder,
}

impl Harness {
    fn start() -> Self {
        let folder = TempFolder::new();
        let (tx, requests) = mpsc::channel();
        let bridge = Bridge::open(&folder.path().join("run"), move |request| {
            let _ = tx.send(request);
        })
        .unwrap();
        Self {
            bridge,
            requests,
            _folder: folder,
        }
    }

    fn next(&self) -> Request {
        self.requests
            .recv_timeout(PATIENCE)
            .expect("no request arrived")
    }
}

fn session(n: u128) -> SessionId {
    Uuid::from_u128(n).into()
}

fn worker() -> Role {
    Role::Worker {
        space: Space::without_project(Uuid::from_u128(1).into()),
        item: None,
        parent: None,
    }
}

fn home() -> Role {
    Role::Home(Space::without_project(Uuid::from_u128(1).into()))
}

#[cfg(unix)]
type PipeWriter = UnixStream;
#[cfg(windows)]
type PipeWriter = std::io::PipeWriter;

#[cfg(unix)]
fn pipe_pair() -> (UnixStream, UnixStream) {
    UnixStream::pair().unwrap()
}

#[cfg(windows)]
fn pipe_pair() -> (std::io::PipeReader, std::io::PipeWriter) {
    std::io::pipe().unwrap()
}

struct McpClient {
    stdin: Option<PipeWriter>,
    lines: Receiver<Value>,
    handle: JoinHandle<(ExitCode, String)>,
}

impl McpClient {
    fn start(access: &Access) -> Self {
        let (in_read, in_write) = pipe_pair();
        let (out_read, out_write) = pipe_pair();
        let access_owned = access.clone();
        let handle = thread::spawn(move || {
            let mut err = Vec::new();
            let code = mcp_with(&access_owned, in_read, out_write, &mut err);
            (code, String::from_utf8_lossy(&err).into_owned())
        });
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(out_read).lines().map_while(Result::ok) {
                if let Ok(parsed) = serde_json::from_str::<Value>(&line) {
                    let _ = tx.send(parsed);
                }
            }
        });
        Self {
            stdin: Some(in_write),
            lines,
            handle,
        }
    }

    fn start_debug(folders: Vec<PathBuf>) -> Self {
        let (in_read, in_write) = pipe_pair();
        let (out_read, out_write) = pipe_pair();
        let handle = thread::spawn(move || {
            let code = debug_with(move || folders.clone(), in_read, out_write);
            (code, String::new())
        });
        let (tx, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(out_read).lines().map_while(Result::ok) {
                if let Ok(parsed) = serde_json::from_str::<Value>(&line) {
                    let _ = tx.send(parsed);
                }
            }
        });
        Self {
            stdin: Some(in_write),
            lines,
            handle,
        }
    }

    fn ready_debug(folders: Vec<PathBuf>) -> (Self, Value) {
        let mut client = Self::start_debug(folders);
        client.request(
            0,
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "debugger", "version": "1"}
            }),
        );
        let init = client.next();
        client.notify("notifications/initialized", json!({}));
        (client, init)
    }

    fn ready(access: &Access) -> Self {
        let mut client = Self::start(access);
        client.request(
            0,
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}
            }),
        );
        let init = client.next();
        assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
        client.notify("notifications/initialized", json!({}));
        client
    }

    fn request(&mut self, id: u32, method: &str, params: Value) {
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.stdin.as_mut().unwrap(), "{msg}").unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
        writeln!(self.stdin.as_mut().unwrap(), "{msg}").unwrap();
    }

    fn next(&self) -> Value {
        self.lines.recv_timeout(PATIENCE).expect("no MCP line")
    }

    fn tool_names(&mut self, id: u32) -> Vec<String> {
        self.request(id, "tools/list", json!({}));
        let reply = self.next();
        reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    }

    fn finish(mut self) -> (ExitCode, String) {
        self.stdin.take();
        self.handle.join().unwrap()
    }
}

#[test]
fn mcp_authenticates_tracks_tool_offers_cancels_calls_and_closes_on_revoke() {
    let harness = Harness::start();
    let access = harness.bridge.grant(session(1), worker());

    // Wrong and revoked tokens are refused with an explanation on stderr.
    let mut bad_token = access.clone();
    bad_token[1].1 = "not-a-valid-token".into();
    let (code, err) = McpClient::start(&bad_token).finish();
    assert_eq!(code, ExitCode::FAILURE);
    assert!(err.contains("Mia is not running"), "{err}");

    let revoked = harness.bridge.grant(session(9), worker());
    harness.bridge.revoke(session(9));
    let (code, err) = McpClient::start(&revoked).finish();
    assert_eq!(code, ExitCode::FAILURE);
    assert!(err.contains("Mia is not running"), "{err}");

    // Valid token shakes hands and lists the worker's tools.
    let mut client = McpClient::ready(&access);
    let initial = client.tool_names(1);
    assert!(initial.contains(&"report".into()), "{initial:?}");
    assert!(!initial.contains(&"browser_open".into()));
    assert!(!initial.contains(&"post".into()));
    assert!(!initial.contains(&"judge".into()));
    assert!(!initial.contains(&"overview".into()));

    // Offering browser, mission judgement, board and changing role each notify `list_changed`.
    harness.bridge.offer_browser(session(1), true);
    assert_eq!(client.next()["method"], "notifications/tools/list_changed");
    assert!(client.tool_names(2).contains(&"browser_open".into()));

    harness.bridge.offer_mission(session(1), InMission::Judges);
    assert_eq!(client.next()["method"], "notifications/tools/list_changed");
    assert!(client.tool_names(3).contains(&"judge".into()));

    harness.bridge.offer_board(session(1));
    assert_eq!(client.next()["method"], "notifications/tools/list_changed");
    assert!(client.tool_names(4).contains(&"post".into()));

    harness.bridge.change_role(session(1), home());
    assert_eq!(client.next()["method"], "notifications/tools/list_changed");
    assert!(client.tool_names(5).contains(&"overview".into()));

    // A canceled tool call suppresses the late answer (`Err(Gone)`), while the next call succeeds.
    client.request(
        10,
        "tools/call",
        json!({"name": "overview", "arguments": {}}),
    );
    let first = harness.next();
    assert_eq!(first.session, session(1));
    let Ask::Call(Call::Overview {}, canceled_answer) = first.ask else {
        panic!("expected overview call");
    };
    client.notify("notifications/cancelled", json!({"requestId": 10}));

    client.request(
        11,
        "tools/call",
        json!({"name": "overview", "arguments": {}}),
    );
    let second = harness.next();
    let Ask::Call(Call::Overview {}, live_answer) = second.ask else {
        panic!("expected second overview call");
    };
    assert_eq!(canceled_answer.send(ToolResult::ok("too late")), Err(Gone));
    assert_eq!(live_answer.send(ToolResult::ok("current overview")), Ok(()));

    let reply = client.next();
    assert_eq!(reply["id"], 11);
    assert_eq!(reply["result"]["content"][0]["text"], "current overview");

    // Revoking the session closes active MCP connections immediately without waiting for stdin EOF.
    harness.bridge.revoke(session(1));
    assert!(
        client.lines.recv_timeout(PATIENCE).is_err(),
        "connection stayed open after revoke"
    );
    let (code, _) = client.finish();
    assert_eq!(code, ExitCode::SUCCESS);
}

fn run_hook_sync(
    access: &Access,
    event: &str,
    wait: bool,
    input: impl Read + Send + 'static,
) -> (ExitCode, String, String) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = hook_with(access, event, wait, input, &mut out, &mut err);
    (
        code,
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
    )
}

#[test]
fn hooks_deliver_events_wait_for_mail_fail_open_within_limit_and_end_on_revoke() {
    let harness = Harness::start();
    let access = harness.bridge.grant(session(2), home());

    // Non-waiting hook carries input unchanged and returns Mia's stdout, stderr and exit code.
    let hook_access = access.clone();
    let hook_job = thread::spawn(move || {
        run_hook_sync(&hook_access, "Stop", false, "{\"ok\":true}\n".as_bytes())
    });
    let req = harness.next();
    assert_eq!(req.session, session(2));
    let Ask::Hook(said, responder) = req.ask else {
        panic!("expected Hook");
    };
    assert_eq!(
        (said.event.as_str(), said.input.as_str()),
        ("Stop", "{\"ok\":true}\n")
    );
    let mail = HookOutput {
        stdout: "{\"decision\":\"continue\"}".into(),
        stderr: "note\n".into(),
        code: 2,
    };
    assert_eq!(responder.send(mail.clone()), Ok(()));
    let (code, out, err) = hook_job.join().unwrap();
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(out, mail.stdout);
    assert_eq!(err, mail.stderr);

    // Waiting hook stays open until answered, while revoking another session ends its waiting hook silently.
    let wait_access = access.clone();
    let waiting_job =
        thread::spawn(move || run_hook_sync(&wait_access, "SessionStart", true, "{}".as_bytes()));
    let Ask::WaitingHook(waiting_said, waiting_responder) = harness.next().ask else {
        panic!("expected WaitingHook");
    };
    assert_eq!(waiting_said.event, "SessionStart");

    let doomed_access = harness.bridge.grant(session(3), home());
    let doomed_job =
        thread::spawn(move || run_hook_sync(&doomed_access, "Stop", true, "{}".as_bytes()));
    let Ask::WaitingHook(_, doomed_responder) = harness.next().ask else {
        panic!("expected second WaitingHook");
    };
    harness.bridge.revoke(session(3));
    assert_eq!(
        doomed_job.join().unwrap(),
        (ExitCode::SUCCESS, String::new(), String::new())
    );
    assert_eq!(doomed_responder.send(mail.clone()), Err(Gone));

    assert_eq!(waiting_responder.send(mail.clone()), Ok(()));
    assert_eq!(
        waiting_job.join().unwrap(),
        (ExitCode::from(2), mail.stdout.clone(), mail.stderr.clone())
    );

    // Wrong token fails open quickly and silently.
    let mut wrong = access.clone();
    wrong[1].1 = "wrong".into();
    assert_eq!(
        run_hook_sync(&wrong, "Stop", false, "{}".as_bytes()),
        (ExitCode::SUCCESS, String::new(), String::new())
    );

    // An engine that never answers within 2 seconds fails open silently and marks the responder Gone.
    let slow_access = access.clone();
    let started = Instant::now();
    let slow_job =
        thread::spawn(move || run_hook_sync(&slow_access, "PreToolUse", false, "{}".as_bytes()));
    let Ask::Hook(_, held_responder) = harness.next().ask else {
        panic!("expected Hook");
    };
    assert_eq!(
        slow_job.join().unwrap(),
        (ExitCode::SUCCESS, String::new(), String::new())
    );
    assert!(started.elapsed() >= Duration::from_millis(1800));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(held_responder.send(mail), Err(Gone));

    // An agent that never closes hook stdin also fails open silently after 2 seconds.
    let (never_closed_read, _keep_open) = pipe_pair();
    let unclosed_started = Instant::now();
    assert_eq!(
        run_hook_sync(&access, "Stop", false, never_closed_read),
        (ExitCode::SUCCESS, String::new(), String::new())
    );
    assert!(unclosed_started.elapsed() >= Duration::from_millis(1800));

    // Once Bridge is dropped, hooks fail open immediately in silence.
    drop(harness.bridge);
    let gone_started = Instant::now();
    assert_eq!(
        run_hook_sync(&access, "Stop", true, "{}".as_bytes()),
        (ExitCode::SUCCESS, String::new(), String::new())
    );
    assert!(gone_started.elapsed() < Duration::from_secs(1));
}

struct ExternalDebugServer {
    child: Child,
    _hold_open: ChildStdin,
}

impl ExternalDebugServer {
    fn spawn(folder: &Path, data: &Path) -> Self {
        let mut child = Command::new(env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "external_debuggable_mia_helper",
                "--nocapture",
            ])
            .env("MIA_BRIDGE_TEST_DEBUG_FOLDER", folder)
            .env("MIA_BRIDGE_TEST_DEBUG_DATA", data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let server = Self {
            child,
            _hold_open: stdin,
        };
        let mut line = String::new();
        while stdout.read_line(&mut line).unwrap() > 0 {
            if line.contains("READY") {
                return server;
            }
            line.clear();
        }
        panic!("external debug helper exited before becoming ready");
    }
}

impl Drop for ExternalDebugServer {
    fn drop(&mut self) {
        // Dropping `_hold_open` after `Drop` would wait too late; kill or close explicitly.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
#[ignore = "child helper spawned by debugging_dispatches_tools_and_refuses_descendants"]
fn external_debuggable_mia_helper() {
    let folder = PathBuf::from(env::var_os("MIA_BRIDGE_TEST_DEBUG_FOLDER").unwrap());
    let data = PathBuf::from(env::var_os("MIA_BRIDGE_TEST_DEBUG_DATA").unwrap());
    let _debugging = Debugging::open(&folder, &data, |question, answer| {
        let reply = match question.read() {
            Ok(call) => ToolResult::ok(format!("{call:?}")),
            Err(advice) => ToolResult::error(advice),
        };
        let _ = answer.send(reply);
    })
    .unwrap();
    println!("READY");
    let _ = std::io::stdout().flush();
    let mut sink = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut sink);
}

#[test]
fn debugging_dispatches_window_page_and_service_tools_and_refuses_mias_own_children() {
    // Schema-driven DebugQuestion::read routes every WindowCall, PageCall<Surface> and MiaCall.
    let read = |tool: &str, arguments: Value| {
        serde_json::from_value::<DebugQuestion>(json!({"tool": tool, "arguments": arguments}))
            .unwrap()
            .read()
    };
    assert_eq!(
        read(
            "mia_mouse",
            json!({"at": 7, "button": "right", "clicks": 2})
        ),
        Ok(DebugCall::Window(WindowCall::MiaMouse {
            at: Spot::Element(7),
            to: None,
            button: Button::Right,
            clicks: Some(2),
        }))
    );
    assert_eq!(
        read("mia_resize", json!({"width": 1280, "height": 800})),
        Ok(DebugCall::Window(WindowCall::MiaResize {
            width: 1280,
            height: 800,
        }))
    );
    assert_eq!(
        read("mia_frames", json!({})),
        Ok(DebugCall::Window(WindowCall::MiaFrames {}))
    );
    assert!(matches!(
        read("browser_snapshot", json!({"page": "mia"})),
        Ok(DebugCall::Page(PageCall::BrowserSnapshot {
            page: Surface::Window(_),
            ..
        }))
    ));
    assert_eq!(
        read("mia_state", json!({"at": "/sessions", "limit": 500})),
        Ok(DebugCall::Mia(MiaCall::MiaState {
            at: Some("/sessions".into()),
            limit: Some(500),
        }))
    );
    let advice = read("mia_resize", json!({"width": 1280})).unwrap_err();
    assert!(
        advice.contains("JSON schema") && advice.contains("height"),
        "{advice}"
    );

    // Same-process Debugging refuses connections from Mia's own process tree via `/proc`.
    let temp = TempFolder::new();
    let own_run = temp.path().join("own-run");
    let own_data = temp.path().join("own-data");
    let _own = Debugging::open(&own_run, &own_data, |_, answer| {
        let _ = answer.send(ToolResult::ok("unreachable"));
    })
    .unwrap();
    assert!(Debugging::is_open(&own_run));

    let (mut self_debug, init) = McpClient::ready_debug(vec![own_run]);
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("mia --debug")
    );
    let offered = self_debug.tool_names(1);
    assert!(offered.contains(&"mia_mouse".into()));
    assert!(offered.contains(&"mia_resize".into()));
    assert!(offered.contains(&"mia_frames".into()));
    assert!(offered.contains(&"browser_snapshot".into()));
    assert!(offered.contains(&"mia_state".into()));
    assert!(!offered.contains(&"browser_open".into()));

    self_debug.request(
        2,
        "tools/call",
        json!({"name": "mia_state", "arguments": {}}),
    );
    let refused = self_debug.next();
    assert_eq!(refused["result"]["isError"], true);
    assert!(
        refused["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("started itself"),
        "{refused}"
    );
    assert_eq!(self_debug.finish().0, ExitCode::SUCCESS);

    // An external non-descendant debugger is accepted and its calls route end-to-end over `debug.sock`.
    let ext_one = temp.path().join("ext-1");
    let data_one = temp.path().join("data-1");
    let _server_one = ExternalDebugServer::spawn(&ext_one, &data_one);

    let (mut ext_client, _) = McpClient::ready_debug(vec![ext_one.clone()]);
    ext_client.request(
        3,
        "tools/call",
        json!({"name": "mia_resize", "arguments": {"width": 1440, "height": 900}}),
    );
    let resized = ext_client.next();
    assert_eq!(resized["result"]["isError"], false, "{resized}");
    assert!(
        resized["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("MiaResize"),
        "{resized}"
    );

    ext_client.request(
        4,
        "tools/call",
        json!({"name": "mia_resize", "arguments": {"width": 1440}}),
    );
    let bad_args = ext_client.next();
    assert_eq!(bad_args["result"]["isError"], true);
    assert!(
        bad_args["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("height")
    );
    assert_eq!(ext_client.finish().0, ExitCode::SUCCESS);

    // When several debuggable Mias listen at once, the caller is told how to pick one.
    let ext_two = temp.path().join("ext-2");
    let data_two = temp.path().join("data-2");
    let _server_two = ExternalDebugServer::spawn(&ext_two, &data_two);
    let (mut both_client, _) = McpClient::ready_debug(vec![ext_one, ext_two]);
    both_client.request(
        5,
        "tools/call",
        json!({"name": "mia_state", "arguments": {}}),
    );
    let ambiguous = both_client.next();
    assert_eq!(ambiguous["result"]["isError"], true);
    let msg = ambiguous["result"]["content"][0]["text"].as_str().unwrap();
    assert!(msg.contains("Several are running"), "{msg}");
    assert_eq!(both_client.finish().0, ExitCode::SUCCESS);
}

#[test]
fn mcp_accepts_null_for_optional_collection_arguments_and_rejects_unknown_or_required_nulls() {
    let harness = Harness::start();
    let access = harness.bridge.grant(session(7), home());
    harness.bridge.offer_mission(session(7), InMission::Leads);
    harness.bridge.offer_board(session(7));

    let mut client = McpClient::ready(&access);

    // Optional `Vec` fields passed as `null` fall back to empty collections.
    client.request(
        1,
        "tools/call",
        json!({
            "name": "add_part",
            "arguments": {
                "title": "Codec",
                "done_means": "Tests pass.",
                "owns": null,
                "after": null,
                "judges": null,
            },
        }),
    );
    let Ask::Call(Call::AddPart(part), answer) = harness.next().ask else {
        panic!("expected AddPart");
    };
    assert!(part.owns.is_empty() && part.after.is_empty() && part.judges.is_empty());
    answer.send(ToolResult::ok("ok")).unwrap();
    assert_eq!(client.next()["result"]["isError"], false);

    client.request(
        2,
        "tools/call",
        json!({
            "name": "post",
            "arguments": {
                "text": "Contract ready",
                "wakes": null,
                "item": null,
                "answers": null,
            },
        }),
    );
    let Ask::Call(Call::Post(post), answer) = harness.next().ask else {
        panic!("expected Post");
    };
    assert!(post.wakes.is_empty() && post.item.is_none() && post.answers.is_none());
    answer.send(ToolResult::ok("ok")).unwrap();
    assert_eq!(client.next()["result"]["isError"], false);

    // Unknown fields set to `null` and required fields set to `null` are still rejected.
    client.request(
        3,
        "tools/call",
        json!({"name": "reply", "arguments": {"message": 1, "text": "ok", "extra": null}}),
    );
    let unknown_reply = client.next();
    assert_eq!(unknown_reply["result"]["isError"], true);
    assert!(
        unknown_reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("unknown field `extra`")
    );

    client.request(
        4,
        "tools/call",
        json!({"name": "reply", "arguments": {"message": 1, "text": null}}),
    );
    let null_required = client.next();
    assert_eq!(null_required["result"]["isError"], true);

    assert_eq!(client.finish().0, ExitCode::SUCCESS);
}

#[test]
fn bridge_refuses_a_second_listener_and_cleans_up_its_socket_file_on_drop() {
    let temp = TempFolder::new();
    let run = temp.path().join("run");
    let first = Bridge::open(&run, |_| {}).unwrap();
    assert!(run.join("mia.sock").exists());

    let second = Bridge::open(&run, |_| {});
    assert_eq!(
        second.err().map(|error| error.kind()),
        Some(std::io::ErrorKind::AddrInUse)
    );

    drop(first);
    assert!(!run.join("mia.sock").exists());
    let reopened = Bridge::open(&run, |_| {}).unwrap();
    drop(reopened);
}
