//! `mia mcp` for whoever debugs mia: a real client, a real mia and a real desktop.

use std::{
    fs,
    io::{BufRead as _, BufReader, Write as _},
    os::unix::fs::PermissionsExt as _,
    path::Path,
    process::{Child, ChildStdin, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::RgbImage;
use mock_api::{Answer, MockApi};
use serde_json::{Value, json};

use crate::{codex::Codex, desktop::*, script, work::Work};

/// An MCP client with the tools of `mia mcp`.
struct Tools {
    server: Child,
    stdin: ChildStdin,
    answers: Receiver<Value>,
    /// How many requests there were.
    asked: u64,
}

impl Tools {
    fn on(desktop: &Desktop, arguments: &[&str]) -> Self {
        let mut server = desktop.command(env!("CARGO_BIN_EXE_mia"));
        let mut server = server
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let said = BufReader::new(server.stdout.take().unwrap());
        let (tell, answers) = mpsc::channel();
        thread::spawn(move || {
            for line in said.lines().map_while(Result::ok) {
                let _ = tell.send(serde_json::from_str(&line).unwrap());
            }
        });
        let mut tools = Self {
            stdin: server.stdin.take().unwrap(),
            server,
            answers,
            asked: 0,
        };
        let about = tools.ask("initialize", json!({"protocolVersion": "2025-11-25"}));
        assert!(about["instructions"].as_str().unwrap().contains("--debug"));
        tools
    }

    #[track_caller]
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.send(method, params);
        self.answer()
    }

    fn send(&mut self, method: &str, params: Value) {
        self.asked += 1;
        let request =
            json!({"jsonrpc": "2.0", "id": self.asked, "method": method, "params": params});
        writeln!(self.stdin, "{request}").unwrap();
    }

    #[track_caller]
    fn answer(&mut self) -> Value {
        let mut answer = self.answers.recv_timeout(PATIENCE).expect("no answer");
        assert_eq!(answer["id"], self.asked, "{answer}");
        assert!(answer.get("error").is_none(), "{answer}");
        answer["result"].take()
    }

    /// The only thing that a tool answers with, or why it refused.
    #[track_caller]
    fn result(answer: &Value) -> Result<Value, String> {
        let [content] = &answer["content"].as_array().unwrap()[..] else {
            panic!("{answer}");
        };
        match answer["isError"].as_bool().unwrap() {
            true => Err(content["text"].as_str().unwrap().into()),
            false => Ok(content.clone()),
        }
    }

    #[track_caller]
    fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        let answer = self.ask("tools/call", json!({"name": tool, "arguments": arguments}));
        let content = Self::result(&answer)?;
        Ok(serde_json::from_str(content["text"].as_str().unwrap()).unwrap())
    }

    #[track_caller]
    fn does(&mut self, tool: &str, arguments: Value) -> Value {
        self.call(tool, arguments)
            .unwrap_or_else(|refusal| panic!("{tool}: {refusal}"))
    }

    #[track_caller]
    fn picture(&mut self, arguments: Value) -> RgbImage {
        let call = json!({"name": "browser_screenshot", "arguments": arguments});
        let content = Self::result(&self.ask("tools/call", call)).unwrap();
        assert_eq!(content["mimeType"], "image/png");
        let png = BASE64_STANDARD.decode(content["data"].as_str().unwrap());
        image::load_from_memory(&png.unwrap()).unwrap().into_rgb8()
    }

    #[track_caller]
    fn outline(&mut self) -> String {
        let snapshot = self.does("browser_snapshot", json!({"page": "mia"}));
        snapshot["untrusted_content"].as_str().unwrap().into()
    }

    /// The window is open and has come to rest.
    #[track_caller]
    fn wait_for_window(&mut self, desktop: &Desktop) {
        let arguments = json!({"page": "mia", "loaded": true});
        desktop.wait_until("the tools of mia", |_| {
            self.call("browser_wait", arguments.clone()).is_ok()
        });
    }

    #[track_caller]
    fn waits_for(&mut self, words: &str) {
        let arguments = json!({"page": "mia", "present": words, "seconds": 50});
        if let Err(refusal) = self.call("browser_wait", arguments) {
            panic!("no {words}: {refusal}\n{}", self.outline());
        }
    }

    /// The first thing in the window whose line has these words.
    #[track_caller]
    fn sees(&mut self, words: &str) -> Seen {
        let outline = self.outline();
        let line = outline.lines().find(|line| line.contains(words));
        Seen::read(line.unwrap_or_else(|| panic!("no {words} in\n{outline}")))
    }

    #[track_caller]
    fn fills(&mut self, words: &str, text: &str) {
        let element = self.sees(words).number;
        let field = json!({"page": "mia", "element": element, "text": text});
        self.does("browser_fill", field);
    }

    #[track_caller]
    fn clicks(&mut self, words: &str) {
        let element = self.sees(words).number;
        self.does("browser_click", json!({"page": "mia", "element": element}));
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// One line of an outline.
struct Seen {
    line: String,
    number: Option<u32>,
    /// Left, top, width and height.
    room: [u32; 4],
}

impl Seen {
    fn read(line: &str) -> Self {
        let number = line.rsplit_once(" [").and_then(|(_, number)| {
            let number = number.strip_suffix(']')?;
            number.parse().ok()
        });
        let room = line.split_once(" box=").unwrap().1;
        let room = room.split(' ').next().unwrap();
        let room = room.split(',').map(|edge| edge.parse().unwrap());
        Self {
            line: line.into(),
            number,
            room: room.collect::<Vec<_>>().try_into().unwrap(),
        }
    }
}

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

    let _mia = desktop.start(&["--debug"]);
    let mut tools = Tools::on(&desktop, &["mcp"]);
    tools.wait_for_window(&desktop);
    tools.clicks(r#"button "New bot""#);
    tools.fills(r#"textbox "Name""#, "阿青");
    tools.clicks(r#"button "Create 阿青""#);
    tools.waits_for(r#"textbox "Message"#);
    tools.fills(r#"textbox "Message"#, "做一个文件");
    tools.does("browser_press", json!({"page": "mia", "key": "Enter"}));

    let allow = r#"button "Allow this once""#;
    tools.waits_for(allow);
    assert!(mock.agent.requests()[0].mentions("做一个文件"));
    assert!(!made.exists());
    tools.does("mia_wait", json!({"at": "/bots", "present": "阿青"}));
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
    tools.clicks(r#"tab "Providers""#);
    tools.clicks(r#"button "Add a provider""#);
    tools.clicks(r#" "Another one"#);
    tools.fills(r#"textbox "Key""#, KEY);
    let outline = tools.outline();
    assert!(outline.contains(r#"textbox "Key""#), "{outline}");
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
    let mut late = desktop.command(env!("CARGO_BIN_EXE_mia"));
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
    assert!(refusal.contains("No mia"), "{refusal}");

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
        mia = env!("CARGO_BIN_EXE_mia"),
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
    let server = json!({"command": env!("CARGO_BIN_EXE_mia"), "args": ["mcp"]});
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
    let mia = env!("CARGO_BIN_EXE_mia");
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
