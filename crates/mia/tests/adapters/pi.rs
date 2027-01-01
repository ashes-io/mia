//! Pi, over two of the protocols it speaks.

mod on_terminal;

use std::{
    fs,
    os::unix::{fs::symlink, net::UnixListener},
    path::Path,
};

use mia_bridge::Bridge;
use mia_domain::{
    Effect, Entry, Inquiry, Line, Notice, OptionValue, Outcome, PermissionMode, Response, Role,
    Selection, Space, Subject as About, ToolEnd, Update,
};
use mia_terminal::Key;
use mock_api::Answer;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bench::*,
    scenarios::{goes_no_further, respond},
};

pub(crate) const MESSAGES: Subject = Subject {
    agent: "pi",
    prepare: |url, home| prepare("anthropic-messages", url, home),
    shell: |command, _| shell(command),
    read: |file| ("read", json!({"path": file})),
    write,
    question: Some(question),
    tool_of_mia,
    tells_of_retries: true,
    selections: [
        || selection("anthropic-messages/small", "low"),
        || selection("anthropic-messages/large", "high"),
    ],
    hears_of_commands: Hears::WithTheNextWords,
    options: |request| match request.options["thinking"]["budget_tokens"].as_u64() {
        Some(1111) => json!("low"),
        Some(3333) => json!("high"),
        other => json!(other),
    },
    command: Some(".pi/prompts/release.md"),
    skill: (".agents/skills/release/SKILL.md", "skill:release"),
    terminal: Some(TERMINAL),
};

const RESPONSES: Subject = Subject {
    agent: "pi",
    prepare: |url, home| prepare("openai-responses", url, home),
    shell: |command, _| shell(command),
    read: |file| ("read", json!({"path": file})),
    write,
    question: Some(question),
    tool_of_mia,
    tells_of_retries: true,
    selections: [
        || selection("openai-responses/small", "low"),
        || selection("openai-responses/large", "high"),
    ],
    hears_of_commands: Hears::WithTheNextWords,
    options: |request| request.options["reasoning"]["effort"].clone(),
    command: Some(".pi/prompts/release.md"),
    skill: (".agents/skills/release/SKILL.md", "skill:release"),
    terminal: Some(TERMINAL),
};

const TERMINAL: OwnInterface = OwnInterface {
    // Pi trusts the folder because mia tells it to, and has nothing to set up.
    set_up: |_, _| {},
    accept: Key::Enter,
    begin_again: "/new",
    leave: "/quit",
};

fn prepare(protocol: &str, url: &str, home: &Path) -> Vec<(String, String)> {
    let models = ["usual", "small", "large"]
        .map(|id| json!({"id": id, "reasoning": true, "input": ["text", "image"]}));
    let provider = |api: &str, path: &str| json!({"baseUrl": format!("{url}{path}"), "api": api, "apiKey": "dummy", "models": models});
    let models = json!({"providers": {
        "anthropic-messages": provider("anthropic-messages", ""),
        "openai-responses": provider("openai-responses", "/v1"),
    }});
    let settings = json!({
        "defaultProvider": protocol,
        "defaultModel": "usual",
        "retry": {"maxRetries": 1, "baseDelayMs": 10},
        "thinkingBudgets": {"low": 1111, "medium": 2222, "high": 3333},
        // Else it finds nothing to compact in the few words of a test.
        "compaction": {"keepRecentTokens": 1},
    });
    let folder = home.join(".pi/agent");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("models.json"), models.to_string()).unwrap();
    fs::write(folder.join("settings.json"), settings.to_string()).unwrap();
    vec![("PI_OFFLINE".into(), "1".into())]
}

fn shell(command: &str) -> (&'static str, Value) {
    ("bash", json!({"command": command}))
}

fn write(file: &Path, content: &str) -> (&'static str, Value) {
    ("write", json!({"path": file, "content": content}))
}

fn question(question: &str, answers: &[&str]) -> (&'static str, Value) {
    let answers: Vec<_> = answers
        .iter()
        .map(|text| json!({"text": text, "detail": format!("Take {text}")}))
        .collect();
    (
        "mia_question",
        json!({"question": question, "answers": answers}),
    )
}

fn tool_of_mia(name: &str, arguments: Value) -> (String, Value) {
    (format!("mcp__mia__{name}"), arguments)
}

fn selection(model: &str, thinking: &str) -> Selection {
    Selection {
        model: Some(model.into()),
        options: [("thinking".into(), OptionValue::Text(thinking.into()))].into(),
    }
}

mod messages {
    crate::every_scenario!(super::MESSAGES);
    crate::every_scenario_on_a_terminal!(super::MESSAGES);
}

mod responses {
    crate::every_scenario!(super::RESPONSES);
    crate::every_scenario_on_a_terminal!(super::RESPONSES);
}

/// Installs an extension of the user's own.
fn install(bench: &Bench, script: &str) {
    let folder = bench.home.join(".pi/agent/extensions");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("own.js"), script).unwrap();
}

/// Changes one of the user's settings.
fn set(bench: &Bench, name: &str, value: Value) {
    let file = bench.home.join(".pi/agent/settings.json");
    let mut settings: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    settings[name] = value;
    fs::write(file, settings.to_string()).unwrap();
}

/// What the user is asked, and the answers to pick from.
#[track_caller]
fn decision(inquiry: &Inquiry) -> (&str, Vec<&str>) {
    let About::Decisions(decisions) = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    let answers = decisions[0].answers.iter().map(|answer| &*answer.text);
    (&decisions[0].question, answers.collect())
}

fn remarks(updates: &[Update]) -> Vec<String> {
    let remark = |entry| match entry {
        Entry::Notice(Notice::Remark(words)) => Some(words),
        _ => None,
    };
    entries(updates).into_iter().filter_map(remark).collect()
}

#[test]
fn an_edit_is_shown_where_it_was_made_in_the_file() {
    let bench = Bench::new(&MESSAGES);
    let file = bench.folder.join("numbers.txt");
    fs::write(&file, "1\n2\n3\n4\n5\n6\n7\n8\n").unwrap();
    let edit = json!({"path": "numbers.txt", "edits": [{"oldText": "7", "newText": "seven"}]});
    bench.mock.agent.push(Answer::new().call("edit", edit));
    bench.mock.agent.push(Answer::new().text("Edited."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::AcceptEdits;
    let mut session = bench.open(setup);

    session.say("Edit it");
    let entries = entries(&session.turn());
    let [Entry::Tool { call, end, output }, ..] = &entries[..] else {
        panic!("{entries:#?}");
    };
    assert_eq!((*end, &**output), (ToolEnd::Succeeded, ""));
    let [hunk] = &call.changes[0].hunks[..] else {
        panic!("{call:#?}");
    };
    assert_eq!(hunk.start, Some((3, 3)));
    let same = |text: &str| Line::Same(text.into());
    let expected = [
        same("3"),
        same("4"),
        same("5"),
        same("6"),
        Line::Removed("7".into()),
        Line::Added("seven".into()),
        same("8"),
    ];
    assert_eq!(hunk.lines, expected);
}

#[test]
fn only_edits_within_the_project_are_accepted_unasked() {
    let bench = Bench::new(&MESSAGES);
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::AcceptEdits;
    let mut session = bench.open(setup);
    fs::create_dir(bench.folder.join(".git")).unwrap();
    symlink(&bench.home, bench.folder.join("elsewhere")).unwrap();
    symlink(bench.home.join("new"), bench.folder.join("dangling")).unwrap();
    let outside = bench.home.join("absolute");

    for (path, is_asked) in [
        ("new/folder/file", false),
        ("../work/file", false),
        ("../home/file", true),
        ("~/file", true),
        ("elsewhere/file", true),
        ("elsewhere/new/file", true),
        ("dangling", true),
        (".git/config", true),
        ("new/.pi/settings.json", true),
        (outside.to_str().unwrap(), true),
    ] {
        let arguments = json!({"path": path, "content": "text"});
        bench
            .mock
            .agent
            .push(Answer::new().call("write", arguments));
        bench.mock.agent.push(Answer::new().text("Done."));
        session.say("Write it");
        if is_asked {
            let (_, inquiry) = session.asks();
            respond(&session, &inquiry, Effect::Deny);
        }
        let updates = session.turn();
        let asked = |update: &Update| matches!(update, Update::Asking(_));
        assert!(!updates.iter().any(asked), "{path}: {updates:#?}");
        let end = match &entries(&updates)[..] {
            [Entry::Answered { .. }, Entry::Tool { end, .. }, ..]
            | [Entry::Tool { end, .. }, ..] => *end,
            other => panic!("{other:#?}"),
        };
        let expected = if is_asked {
            ToolEnd::Denied
        } else {
            ToolEnd::Succeeded
        };
        assert_eq!(end, expected, "{path}");
    }
}

#[test]
fn what_is_allowed_for_the_session_is_that_command_alone() {
    let bench = Bench::new(&MESSAGES);
    for command in ["touch one", "touch two"] {
        let (tool, arguments) = shell(command);
        bench.mock.agent.push(Answer::new().call(tool, arguments));
    }
    bench.mock.agent.push(Answer::new().text("Done."));
    let mut session = bench.open(bench.setup());
    session.say("Run them");
    let (_, inquiry) = session.asks();
    let About::Tool { approvals, .. } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    assert_eq!(approvals[1].scope.as_deref(), Some("touch one"));
    respond(&session, &inquiry, Effect::AllowForSession);
    let (_, inquiry) = session.asks();
    respond(&session, &inquiry, Effect::Deny);
    session.turn();
    assert!(bench.folder.join("one").exists());
    assert!(!bench.folder.join("two").exists());
}

#[test]
fn a_script_is_asked_about_what_it_does_and_not_for_itself() {
    let bench = Bench::new(&MESSAGES);
    set(&bench, "defaultTools", json!(["+codemode"]));
    let code = "await tools.bash({command: 'touch made.txt'}); return 'over'";
    let script = Answer::new().call("codemode", json!({"code": code}));
    bench.mock.agent.push(script);
    bench.mock.agent.push(Answer::new().text("Done."));
    let mut session = bench.open(bench.setup());

    session.say("Run a script");
    let (_, inquiry) = session.asks();
    let About::Tool { call, .. } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    assert_eq!(call.title, "touch made.txt");
    respond(&session, &inquiry, Effect::Deny);
    session.turn();
    assert!(!bench.folder.join("made.txt").exists());
}

#[test]
fn what_a_command_printed_is_shown_whether_it_failed_or_not() {
    let bench = Bench::new(&MESSAGES);
    for command in ["echo out; echo err >&2", "echo out; exit 3"] {
        let (tool, arguments) = shell(command);
        bench.mock.agent.push(Answer::new().call(tool, arguments));
    }
    bench.mock.agent.push(Answer::new().text("Done."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open(setup);
    session.say("Run them");
    let output = |entry| match entry {
        Entry::Tool { end, output, .. } => Some((end, output.trim().to_owned())),
        _ => None,
    };
    let outputs = entries(&session.turn()).into_iter().filter_map(output);
    let expected = [
        (ToolEnd::Succeeded, "out\nerr"),
        (ToolEnd::Failed, "out\n\n\nCommand exited with code 3"),
    ]
    .map(|(end, output)| (end, output.to_owned()));
    assert_eq!(outputs.collect::<Vec<_>>(), expected);
}

#[test]
fn the_user_is_told_when_the_conversation_was_compacted() {
    let bench = Bench::new(&MESSAGES);
    install(
        &bench,
        r#"export default (pi) => pi.registerCommand("shrink", { handler: (_, ctx) =>
            new Promise((onComplete, onError) => ctx.compact({ onComplete, onError })) })"#,
    );
    bench
        .mock
        .agent
        .always(Answer::new().text("Much was said."));
    bench
        .mock
        .plain
        .always(Answer::new().text("The user talked."));
    let mut session = bench.open(bench.setup());
    for words in ["Talk", "Talk more"] {
        session.say(words);
        session.turn();
    }
    session.say("/shrink");
    let updates = session.turn();
    let compacted = Entry::Notice(Notice::Compacted);
    assert!(entries(&updates).contains(&compacted), "{updates:#?}");
    let Some(Entry::Ended { usage, .. }) = entries(&updates).pop() else {
        panic!("{updates:#?}");
    };
    // Pi sums up what is old and the beginning of what it keeps, each by itself.
    let asked = bench.mock.plain.requests().len() as u64;
    assert_eq!(usage.unwrap().input, 100 * asked);
    session.say("Which was it?");
    session.turn();
    assert!(mentions(
        bench.mock.agent.requests().last().unwrap(),
        "The user talked."
    ));
}

#[test]
fn the_dialogs_of_other_extensions_reach_the_user() {
    let bench = Bench::new(&MESSAGES);
    install(
        &bench,
        r#"export default (pi) => pi.registerCommand("deploy", { handler: async (_, { ui }) => {
            const where = await ui.select("Where to?", ["Test", "Live"]);
            const sure = await ui.confirm("Deploy?", "It takes a while.");
            const name = await ui.input("Name it");
            const notes = await ui.editor("Notes", "None");
            ui.notify(JSON.stringify([where, sure, name, notes]));
        }})"#,
    );
    let mut session = bench.open(bench.setup());
    let deploy = session.say("/deploy");
    for (question, answers, answer) in [
        ("Where to?", vec!["Test", "Live"], "Live"),
        ("Deploy?\n\nIt takes a while.", vec!["Yes", "No"], "Yes"),
        ("Name it", vec![], "Friday"),
        ("Notes", vec!["None"], "None"),
    ] {
        let (_, inquiry) = session.asks();
        assert_eq!(decision(&inquiry), (question, answers));
        let response = Response::Answers(vec![vec![answer.into()]]);
        session.agent().answer(&inquiry.id, response);
    }
    // The command ends without a turn of the model.
    let updates = session.turn();
    assert!(taken(&updates, deploy).is_some());
    assert_eq!(remarks(&updates), [r#"["Live",true,"Friday","None"]"#]);
    assert_eq!(outcome(&updates), Outcome::Completed);
    assert!(bench.mock.agent.requests().is_empty());
}

#[test]
fn a_dialog_that_closes_by_itself_is_withdrawn() {
    let bench = Bench::new(&MESSAGES);
    install(
        &bench,
        r#"export default (pi) => pi.registerCommand("hurry", { handler: async (_, { ui }) => {
            await ui.select("Quick!", ["Yes"], { timeout: 50 });
            await ui.input("Then take your time");
        }})"#,
    );
    let mut session = bench.open(bench.setup());
    session.say("/hurry");
    let (_, first) = session.asks();
    let (updates, second) = session.asks();
    assert!(updates.contains(&Update::Withdrawn(first.id)));
    let response = Response::Answers(vec![vec!["Now".into()]]);
    session.agent().answer(&second.id, response);
    session.turn();
}

#[test]
fn an_interrupt_dismisses_a_dialog_outside_of_a_turn() {
    let bench = Bench::new(&MESSAGES);
    install(
        &bench,
        r#"export default (pi) => pi.registerCommand("ask", { handler: async (_, { ui }) => {
            await ui.input("Well?");
        }})"#,
    );
    let mut session = bench.open(bench.setup());
    session.say("/ask");
    let (_, inquiry) = session.asks();
    session.agent().interrupt();
    session.until(|update| *update == Update::Withdrawn(inquiry.id.clone()));
    bench.mock.agent.push(Answer::new().text("Here I am."));
    session.say("Still there?");
    let updates = session.until(|update| *update == Update::Entry(text("Here I am.")));
    assert!(!updates.is_empty());
}

#[test]
fn what_only_its_own_interface_has_stays_away_from_the_model() {
    goes_no_further(&MESSAGES, "settings");
}

#[test]
fn a_second_mark_keeps_a_command_from_the_model() {
    let bench = Bench::new(&MESSAGES);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());

    session.run("!echo $((6 * 7)) secrets");
    let updates = session.turn();
    let Entry::Tool { call, output, .. } = &entries(&updates)[0] else {
        panic!("{updates:#?}");
    };
    assert_eq!(
        (&*call.title, &**output),
        ("echo $((6 * 7)) secrets", "42 secrets")
    );
    session.say("Hello");
    session.turn();
    let request = &bench.mock.agent.requests()[0];
    assert!(!mentions(request, "42 secrets"), "{request:#?}");
}

#[test]
fn compacting_can_be_stopped() {
    let bench = Bench::new(&MESSAGES);
    let answer = Answer::new().text("Much was said.");
    bench.mock.agent.always(answer);
    bench.mock.plain.always(Answer::new().hold("never"));
    let mut session = bench.open(bench.setup());
    for words in ["Talk", "Talk more"] {
        session.say(words);
        session.turn();
    }

    session.say("/compact");
    bench.mock.plain.wait_for(1);
    session.agent().interrupt();
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Interrupted, "{updates:#?}");

    session.say("Go on");
    assert_eq!(outcome(&session.turn()), Outcome::Completed);
}

#[test]
fn an_interrupt_is_not_overtaken_by_what_was_said_before() {
    let bench = Bench::new(&MESSAGES);
    install(
        &bench,
        // It keeps every prompt for a while before Pi takes it.
        r#"export default (pi) => pi.on("input", () => new Promise((go) => setTimeout(go, 200)))"#,
    );
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());
    let dropped = session.say("Do not do this");
    session.agent().interrupt();
    let second = session.say("But do this");
    let updates = session.until(|update| *update == Update::Entry(text("Fine.")));
    assert_eq!(taken(&updates, dropped), None);
    assert!(taken(&updates, second).is_some());
    let requests = bench.mock.agent.requests();
    let last = requests.last().unwrap();
    assert!(mentions(last, "But do this"), "{:#?}", last.messages);
}

#[test]
fn the_settings_of_the_user_stay_as_they_are() {
    let bench = Bench::new(&MESSAGES);
    let files =
        ["settings.json", "models.json"].map(|name| bench.home.join(".pi/agent").join(name));
    let read = || files.clone().map(|file| fs::read_to_string(file).unwrap());
    let before = read();
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());
    let mut settings = mia_agents::Settings {
        permission: PermissionMode::FullAccess,
        selection: selection("openai-responses/large", "high"),
    };
    session.agent().change(settings.clone());
    session.say("One");
    session.turn();
    settings.selection = Selection::default();
    session.agent().change(settings);
    session.say("Two");
    session.turn();
    session.close();
    assert_eq!(read(), before);
}

#[test]
fn a_pi_without_any_model_says_so() {
    let bench = Bench::new(&MESSAGES);
    fs::remove_dir_all(bench.home.join(".pi")).unwrap();
    let mut session = bench.open(bench.setup());
    let first = session.say("Hello");
    let updates = session.turn();
    assert!(taken(&updates, first).is_some());
    let Outcome::Failed { reason, .. } = outcome(&updates) else {
        panic!("{updates:#?}");
    };
    assert!(reason.contains("model"), "{reason}");
}

#[test]
fn a_model_that_does_not_exist_is_a_remark_and_not_a_crash() {
    let bench = Bench::new(&MESSAGES);
    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());
    session.agent().change(mia_agents::Settings {
        selection: selection("anthropic-messages/gone", "high"),
        ..Default::default()
    });
    session.say("One");
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Completed);
    let remarks = remarks(&updates);
    assert!(
        remarks[0].contains("anthropic-messages/gone"),
        "{remarks:?}"
    );
}

/// Pi goes on without mia's tools, and still asks before it does anything.
#[track_caller]
fn works_without_the_tools_of_mia(bench: &Bench, session: &mut Session) {
    let (tool, arguments) = shell("touch made.txt");
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Done."));
    session.say("Run it");
    let (_, inquiry) = session.asks();
    assert!(!bench.folder.join("made.txt").exists());
    respond(session, &inquiry, Effect::AllowOnce);
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Completed);
    assert!(bench.folder.join("made.txt").exists());
}

#[test]
fn pi_works_when_the_socket_of_mia_is_missing() {
    let bench = Bench::new(&MESSAGES);
    let mut setup = bench.setup();
    setup.mia.access[0].1 = bench.home.join("missing").to_str().unwrap().into();
    let mut session = bench.open(setup);
    works_without_the_tools_of_mia(&bench, &mut session);
}

#[test]
fn pi_works_when_mia_does_not_answer_on_its_socket() {
    let bench = Bench::new(&MESSAGES);
    let socket = bench.home.join("silent");
    let _listener = UnixListener::bind(&socket).unwrap();
    let mut setup = bench.setup();
    setup.mia.access[0].1 = socket.to_str().unwrap().into();
    let mut session = bench.open(setup);
    works_without_the_tools_of_mia(&bench, &mut session);
}

#[test]
fn pi_works_when_mia_hangs_up_on_a_call() {
    let bench = Bench::new(&MESSAGES);
    let (sender, calls) = std::sync::mpsc::channel();
    let bridge = Bridge::open(&bench.home.join("run"), move |request| {
        let _ = sender.send(request);
    });
    let bridge = bridge.unwrap();
    let mut setup = bench.setup();
    let bot = Role::Home(Space::without_project(Uuid::from_u128(1).into()));
    setup.mia.access = bridge.grant(Uuid::from_u128(2).into(), bot);
    let mut session = bench.open(setup);
    let (tool, arguments) = tool_of_mia("overview", json!({}));
    let call = Answer::new().call(tool, arguments);
    bench.mock.agent.push(call);
    bench.mock.agent.push(Answer::new().text("It is gone."));
    session.say("Look around");
    let call = calls.recv_timeout(PATIENCE).unwrap();
    drop(bridge);
    let updates = session.turn();
    drop(call);
    assert_eq!(outcome(&updates), Outcome::Completed);
    let [Entry::Tool { end, .. }, ..] = &entries(&updates)[..] else {
        panic!("{updates:#?}");
    };
    assert_eq!(*end, ToolEnd::Failed);
    works_without_the_tools_of_mia(&bench, &mut session);
}
