//! `codex app-server`, which can use an MCP server without asking a model.

use std::{
    io::{BufRead as _, BufReader, Write as _},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use serde_json::{Value, json};

/// Far more than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(300);

pub struct Codex {
    child: Child,
    stdin: ChildStdin,
    answers: Receiver<Value>,
    thread: Value,
}

impl Codex {
    /// `codex` is the program with its environment, and `mia` the MCP server as Codex has it in
    /// its configuration.
    pub fn start(mut codex: Command, folder: &Path, mia: Value) -> Self {
        let mut child = codex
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
        let mut codex = Self {
            stdin: child.stdin.take().unwrap(),
            child,
            answers,
            thread: Value::Null,
        };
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
            json!({"cwd": folder, "config": {"mcp_servers.mia": mia}}),
        );
        codex.thread = codex.result()["thread"]["id"].take();
        codex
    }

    fn send(&mut self, method: &str, params: Value) {
        let message = json!({"id": method, "method": method, "params": params});
        writeln!(self.stdin, "{message}").unwrap();
    }

    /// The names of the tools that it has found, in the order of the alphabet.
    pub fn tools(&mut self) -> Vec<String> {
        self.send("mcpServerStatus/list", json!({"threadId": self.thread}));
        let servers = self.result();
        let tools = servers["data"][0]["tools"].as_object().unwrap();
        let mut names: Vec<_> = tools.keys().cloned().collect();
        names.sort();
        names
    }

    pub fn call(&mut self, tool: &str, arguments: Value) {
        let call = json!({
            "threadId": self.thread,
            "server": "mia",
            "tool": tool,
            "arguments": arguments,
        });
        self.send("mcpServer/tool/call", call);
    }

    /// What came of the last call.
    #[track_caller]
    pub fn result(&self) -> Value {
        let mut answer = self.answers.recv_timeout(PATIENCE).expect("no answer");
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].take()
    }
}

impl Drop for Codex {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
