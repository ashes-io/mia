//! `mia mcp` with the MCP clients of real agents, which know nothing of mia.

use std::{path::Path, process::Command};

use mia_bridge::{Ask, Call, Report, ToolResult};
use serde_json::{Value, json};

use crate::{Access, Mia, bot, codex::Codex, session, worker};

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

#[test]
fn codex_lists_and_calls_the_tools() {
    let mia = Mia::start();
    let access = mia.bridge.grant(session(1), worker());
    let home = tempfile::tempdir().unwrap();
    let mut codex = Codex::start(agent("codex", home.path()), home.path(), server(&access));
    let worker_tools = [
        "ask_user",
        "message_bot",
        "read_memory",
        "read_sender",
        "reply",
        "report",
        "search_memory",
    ];
    assert_eq!(codex.tools(), worker_tools);

    let report = json!({"succeeded": true, "text": "All tests pass."});
    codex.call("report", report);
    let Ask::Call(call, responder) = mia.next().ask else {
        panic!("not a call");
    };
    let expected = Call::Report(Report {
        succeeded: true,
        text: "All tests pass.".into(),
        result: None,
    });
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
