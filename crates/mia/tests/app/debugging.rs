//! `mia mcp` for whoever debugs mia: a real client, a real mia and a real desktop.

use std::{
    fs, os::unix::fs::PermissionsExt as _, path::Path, process::Stdio, thread, time::Duration,
};

use mock_api::{Answer, MockApi};
use serde_json::{Value, json};

use crate::{codex::Codex, desktop::*, script, tools::Tools, work::Work};

#[test]
fn whoever_debugs_mia_sees_its_window_and_uses_it() {
    let desktop = Desktop::new();
    let _mia = desktop.start(&["--debug"]);
    desktop.sees_window();
    let mut tools = Tools::on(&desktop, &["mcp"]);
    tools.waits_for("Debugging");
    let pages = tools.does("browser_tabs", json!({}));
    assert_eq!(pages["pages"][0]["id"], "mia");

    tools.clicks(r#"button "Settings""#);
    let group = tools.sees(r#"tab "Look and language""#);
    assert!(group.line.contains(" selected "), "{}", group.line);
    let button = tools.sees(r#"button "Leave the settings""#);

    let picture = tools.picture(json!({"page": "mia"}));
    let page = &tools.does("browser_tabs", json!({}))["pages"][0];
    assert_eq!(
        json!([page["width"], page["height"]]),
        json!([picture.width(), picture.height()])
    );
    let part = tools.picture(json!({"page": "mia", "element": button.number}));
    let [left, top, width, height] = button.room;
    assert_eq!(part.dimensions(), (width, height));
    let same = image::imageops::crop_imm(&picture, left, top, width, height).to_image();
    assert_eq!(part, same);
}

#[test]
fn an_agent_gets_to_work_and_is_allowed_something() {
    let mut desktop = Desktop::new();
    let mock = MockApi::start();
    for (name, value) in Work::environment(&mock) {
        desktop.set(name, &value);
    }
    let made = desktop.home().join("made");
    let command = format!("touch {}", made.display());
    let make = json!({"command": command, "description": "Make a file"});
    mock.agent.push(Answer::new().call("Bash", make));
    mock.agent.push(Answer::new().text("The file is there."));

    let folder = desktop.folder("work");
    let _mia = desktop.start(&["--debug"]);
    let mut tools = Tools::on(&desktop, &["mcp"]);
    tools.wait_for_window(&desktop);
    tools.clicks(r#"button "Add a project""#);
    tools.fills(r#"textbox "Path of the folder""#, folder.to_str().unwrap());
    tools.clicks(r#"button "Add project""#);
    tools.clicks(r#"button "Trust it""#);
    tools.clicks(r#"button "work""#);
    tools.waits_for(r#"textbox "What is to be done"#);
    tools.fills(r#"textbox "What is to be done"#, "做一个文件");
    tools.does("browser_press", json!({"page": "mia", "key": "Enter"}));

    let allow = r#"button "Allow this once""#;
    tools.waits_for(allow);
    assert!(mock.agent.requests()[0].mentions("做一个文件"));
    assert!(!made.exists());
    tools.does("mia_wait", json!({"at": "/bots", "present": "Tech lead"}));
    tools.does("mia_wait", json!({"at": "/sessions", "present": "Asking"}));
    tools.clicks(allow);
    tools.does(
        "mia_wait",
        json!({"at": "/sessions", "absent": "Asking", "seconds": 50}),
    );
    tools.waits_for("The file is there.");
    assert!(made.exists());
    assert!(!tools.outline().contains(allow));
}

#[test]
fn mia_tells_what_it_knows_and_does_things_without_its_window() {
    let desktop = Desktop::new();
    let work = Work::on(&desktop);
    let _mia = desktop.start(&["--debug"]);
    let mut tools = Tools::on(&desktop, &["mcp"]);
    tools.wait_for_window(&desktop);
    work.begins();
    let drawing = tools.does("mia_frames", json!({}));
    assert!(
        drawing["longest"].as_f64() >= drawing["median"].as_f64(),
        "{drawing}"
    );
    desktop.close(&desktop.sees_window());
    desktop.sees_no_window();

    let session = format!("/sessions/{}", work.session);
    let state = json!({"at": format!("{session}/state"), "present": "Working"});
    tools.does("mia_wait", state);
    let title = tools.does("mia_state", json!({"at": format!("{session}/title")}));
    assert_eq!(title, "Speed up the parser");
    let refusal = tools.call("mia_state", json!({"at": "/sessions/none"}));
    let session = work.session.to_string();
    assert!(refusal.unwrap_err().contains(&session));

    let said = tools.does("mia_transcript", json!({"session": session}));
    assert!(said["entries"].to_string().contains("Speed up"), "{said}");
    assert!(
        said["now"]["writing"].to_string().contains("Half of it"),
        "{said}"
    );

    let heard = tools.does(
        "mia_protocol",
        json!({"session": session, "limit": 1_000_000}),
    );
    let has_said = |side: &str, words: &str| {
        let mut said = heard["entries"].as_array().unwrap().iter();
        said.any(|it| it["from"] == side && it.to_string().contains(words))
    };
    assert!(has_said("mia", "Speed up the parser"), "{heard}");
    assert!(has_said("agent", "Half of it"), "{heard}");
    assert!(!heard.to_string().contains(&work.mock.url()), "{heard}");

    let say = json!({"session": session, "words": {"text": "And the lexer"}, "steer": false});
    let say = json!({"command": {"Session": {"Say": say}}});
    tools.does("mia_command", say);
    let queue = json!({"at": format!("/sessions/{session}/queue"), "present": "And the lexer"});
    tools.does("mia_wait", queue);
    let log = tools.does("mia_log", json!({}))["entries"].take();
    let change = log.as_array().unwrap().last().unwrap();
    assert!(
        change["at"].as_str().unwrap().starts_with("/sessions/"),
        "{log}"
    );
    let after = json!({"after": change["number"]});
    assert_eq!(tools.does("mia_log", after)["entries"], json!([]));
    let refusal = tools.call("mia_command", json!({"command": {"Session": {"Fly": 1}}}));
    let refusal = refusal.unwrap_err();
    assert!(
        refusal.contains("Fly") && refusal.contains("Interrupt"),
        "{refusal}"
    );

    // The settings of an agent may hold keys.
    let known = tools.does("mia_state", json!({"limit": 1_000_000}));
    assert!(known["settings"]["agents"].is_string(), "{known}");
    assert!(!known.to_string().contains(&work.mock.url()), "{known}");
    assert!(tools.call("browser_tabs", json!({})).is_err());
}

#[test]
fn a_key_that_is_typed_does_not_come_back() {
    const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";
    let desktop = Desktop::new();
    let _mia = desktop.start(&["--debug"]);
    let mut tools = Tools::on(&desktop, &["mcp"]);
    tools.wait_for_window(&desktop);
    tools.clicks(r#"button "Settings""#);
    tools.clicks(r#"tab "Agents""#);
    tools.clicks(r#"Claude Code"#);
    tools.fills(r#"textbox "Value""#, KEY);
    let outline = tools.outline();
    assert!(outline.contains(r#"textbox "Value""#), "{outline}");
    assert!(!outline.contains("QZQZ"), "{outline}");
}

#[test]
fn nobody_sees_into_a_mia_that_was_not_started_for_it() {
    let desktop = Desktop::new();
    let mut tools = Tools::on(&desktop, &["mcp"]);
    let (mut mia, _) = desktop.open();
    let refusal = tools.call("browser_tabs", json!({})).unwrap_err();
    assert!(refusal.contains("mia --debug --data"), "{refusal}");

    // It does not become one afterwards.
    let mut late = desktop.command(program());
    let late = late.arg("--debug").stderr(Stdio::piped()).output().unwrap();
    assert!(!late.status.success());
    let words = String::from_utf8(late.stderr).unwrap();
    assert!(words.contains("mia quit"), "{words}");
    assert!(tools.call("browser_tabs", json!({})).is_err());
    assert!(mia.is_running());
}

#[test]
fn no_other_user_gets_near_a_mia_that_is_debugged() {
    let desktop = Desktop::new();
    let _mia = desktop.start(&["--debug"]);
    Tools::on(&desktop, &["mcp"]).wait_for_window(&desktop);
    let socket = desktop.run().join("mia/debug.sock");
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&socket), 0o600);
    assert_eq!(mode(socket.parent().unwrap()), 0o700);
}

#[test]
fn of_several_mias_each_is_found_by_its_data() {
    let desktop = Desktop::new();
    let folders = ["one", "two"].map(|name| desktop.folder(name));
    let _mias = folders
        .each_ref()
        .map(|data| desktop.start(&["--debug", "--data", text(data)]));
    let [mut one, mut two] = folders
        .each_ref()
        .map(|data| Tools::on(&desktop, &["mcp", "--data", text(data)]));
    one.wait_for_window(&desktop);
    two.wait_for_window(&desktop);

    let size = json!({"width": 700, "height": 500});
    let page = one.does("mia_resize", size)["page"].take();
    assert_eq!(page, json!({"id": "mia", "width": 700, "height": 500}));
    assert_ne!(two.does("browser_tabs", json!({}))["pages"][0], page);

    let mut any = Tools::on(&desktop, &["mcp"]);
    let refusal = any.call("browser_tabs", json!({})).unwrap_err();
    for folder in &folders {
        assert!(refusal.contains(text(folder)), "{refusal}");
    }
}

#[test]
fn a_mia_that_has_ended_is_found_again_once_it_is_back() {
    let desktop = Desktop::new();
    let mut mia = desktop.start(&["--debug"]);
    let mut tools = Tools::on(&desktop, &["mcp"]);
    tools.wait_for_window(&desktop);

    let never = json!({"page": "mia", "present": "never there", "seconds": 50});
    tools.send(
        "tools/call",
        json!({"name": "browser_wait", "arguments": never}),
    );
    thread::sleep(Duration::from_secs(1));
    desktop.sees_service().signal("KILL");
    let refusal = Tools::result(&tools.answer()).unwrap_err();
    assert!(refusal.contains("has ended"), "{refusal}");
    // The window starts the service again.
    tools.wait_for_window(&desktop);

    let service = desktop.sees_service();
    mia.signal("KILL");
    mia.ends();
    service.ends();
    let refusal = tools.call("browser_tabs", json!({})).unwrap_err();
    assert!(refusal.contains("No Mia"), "{refusal}");

    let _next = desktop.start(&["--debug"]);
    tools.wait_for_window(&desktop);
}

#[test]
fn a_program_that_mia_has_started_is_not_let_in() {
    let desktop = Desktop::new();
    let said = desktop.home().join("said");
    // An agent that has found out how to look into mia.
    let agent = desktop.home().join("agent");
    let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"browser_tabs"}}"#;
    let commands = format!(
        "echo '{call}' | env -u MIA_SOCKET '{mia}' mcp > '{said}.part'\n\
         mv '{said}.part' '{said}'",
        mia = program(),
        said = text(&said),
    );
    script::write(&agent, &commands);
    let _work = Work::with_program(&desktop, &agent);

    let _mia = desktop.start(&["--debug"]);
    desktop.wait_until("the agent", |_| said.exists());
    let answer: Value = serde_json::from_slice(&fs::read(&said).unwrap()).unwrap();
    let refusal = Tools::result(&answer["result"]).unwrap_err();
    assert!(refusal.contains("started itself"), "{refusal}");
}

#[test]
fn claude_code_gets_a_picture_of_mia() {
    let desktop = Desktop::new();
    let _mia = desktop.start(&["--debug"]);
    desktop.sees_window();
    let mock = MockApi::start();
    let look = json!({"page": "mia"});
    mock.agent
        .push(Answer::new().call("mcp__mia__browser_screenshot", look));
    mock.agent.push(Answer::new().text("It looks fine."));
    let server = json!({"command": program(), "args": ["mcp"]});
    let servers = json!({"mcpServers": {"mia": server}}).to_string();
    let mut claude = desktop.command("claude");
    let claude = claude
        .envs(Work::environment(&mock))
        .args(["-p", "Look at mia", "--mcp-config", &servers])
        .args(["--allowedTools", "mcp__mia__browser_screenshot"])
        .output()
        .unwrap();
    assert!(claude.status.success(), "{claude:?}");
    let [_, second] = &mock.agent.requests()[..] else {
        panic!("{:?}", mock.agent.requests());
    };
    let messages = second.http.body["messages"].to_string();
    assert!(
        messages.contains(r#""media_type":"image/png""#),
        "{messages}"
    );
}

#[test]
fn codex_sees_the_window() {
    let desktop = Desktop::new();
    let _mia = desktop.start(&["--debug"]);
    desktop.sees_window();
    let run = desktop.run();
    let mia = program();
    // It passes on only a few variables by itself.
    let mia = json!({"command": mia, "args": ["mcp"], "env": {"XDG_RUNTIME_DIR": run}});
    let mut codex = Codex::start(desktop.command("codex"), &desktop.home(), mia);
    let tools = codex.tools();
    assert!(tools.contains(&"browser_snapshot".into()), "{tools:?}");
    codex.call("browser_snapshot", json!({"page": "mia"}));
    let answer = codex.result();
    let words = answer["content"][0]["text"].as_str().unwrap();
    assert!(words.contains("Debugging"), "{words}");
}
