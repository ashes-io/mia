//! `mia mcp` with the MCP clients of real agents, which know nothing of mia.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};

use mia_bridge::{Ask, Call, ToolResult};
use serde_json::{Value, json};

use crate::{Access, Mia, PATIENCE, bot, session, worker};

/// A command that finds nothing of the user's, only an empty home.
fn agent(name: &str, home: &Path) -> Command {
    let mut command = Command::new(name);
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", home)
        .current_dir(home);
    command
}

/// `mia mcp` as an MCP server in the configuration of an agent.
fn server(access: &Access) -> Value {
    let env: serde_json::Map<_, _> = access
        .iter()
        .map(|(name, value)| ((*name).to_owned(), json!(value)))
        .collect();
    json!({"command": env!("CARGO_BIN_EXE_mia"), "args": ["mcp"], "env": env})
}

/// `codex app-server`, which can use an MCP server without asking a model.
struct Codex {
    child: Child,
    stdin: ChildStdin,
    answers: Receiver<Value>,
}

impl Codex {
    fn start(home: &Path) -> Self {
        let mut child = agent("codex", home)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let (sender, answers) = mpsc::channel();
        thread::spawn(move || {
            for line in stdout.lines().map_while(Result::ok) {
                let message: Value = serde_json::from_str(&line).unwrap();
                if message.get("id").is_some() {
                    let _ = sender.send(message);
                }
            }
        });
        Self {
            stdin: child.stdin.take().unwrap(),
            child,
            answers,
        }
    }

    fn send(&mut self, method: &str, params: Value) {
        let message = json!({"id": method, "method": method, "params": params});
        writeln!(self.stdin, "{message}").unwrap();
    }

    fn result(&self) -> Value {
        let mut answer = self.answers.recv_timeout(PATIENCE).expect("no answer");
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].take()
    }

    fn tools(&mut self, thread: &Value) -> Vec<String> {
        self.send("mcpServerStatus/list", json!({"threadId": thread}));
        let servers = self.result();
        let tools = servers["data"][0]["tools"].as_object().unwrap();
        let mut names: Vec<_> = tools.keys().cloned().collect();
        names.sort();
        names
    }
}

impl Drop for Codex {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn codex_lists_and_calls_the_tools() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    let home = tempfile::tempdir().unwrap();
    let mut codex = Codex::start(home.path());
    codex.send(
        "initialize",
        json!({
            "clientInfo": {"name": "mia", "version": "0"},
            "capabilities": {"experimentalApi": true},
        }),
    );
    codex.result();
    codex.send(
        "thread/start",
        json!({"cwd": home.path(), "config": {"mcp_servers.mia": server(&access)}}),
    );
    let thread = codex.result()["thread"]["id"].take();
    let worker_tools = ["ask_user", "message_bot", "read_sender", "reply", "report"];
    assert_eq!(codex.tools(&thread), worker_tools);

    codex.send(
        "mcpServer/tool/call",
        json!({
            "threadId": thread,
            "server": "mia",
            "tool": "report",
            "arguments": {"succeeded": true, "text": "All tests pass."},
        }),
    );
    let Ask::Call(call, responder) = mia.next().ask else {
        panic!("not a call");
    };
    let expected = Call::Report {
        succeeded: true,
        text: "All tests pass.".into(),
    };
    assert_eq!(call, expected);
    responder.send(ToolResult::ok("Your job is over.")).unwrap();
    assert_eq!(
        codex.result()["content"],
        json!([{"type": "text", "text": "Your job is over."}])
    );
}

#[test]
fn claude_code_connects() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), bot());
    let home = tempfile::tempdir().unwrap();
    let claude = |arguments: &[&str]| {
        let output = agent("claude", home.path())
            .args(arguments)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let server = server(&access).to_string();
    claude(&["mcp", "add-json", "--scope", "user", "mia", &server]);
    assert!(claude(&["mcp", "get", "mia"]).contains("Connected"));

    mia.bridge.revoke(session(1));
    assert!(claude(&["mcp", "get", "mia"]).contains("Failed to connect"));
}
