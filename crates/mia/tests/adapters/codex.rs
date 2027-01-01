//! Codex.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

use mia_agents::{Author, Settings};
use mia_bridge::ToolResult;
use mia_domain::{
    ChangeKind, Effect, Entry, Hunk, Inquiry, Line, Mode, Notice, OptionValue, Outcome, Passage,
    PermissionMode, Selection, Signal, StepState, Subject as About, ToolCall, ToolEnd, ToolKind,
    Update,
};
use mia_terminal::Key;
use mock_api::{Answer, Failure, Message, Usage};
use serde_json::{Value, json};

use crate::{
    bench::*,
    on_terminal::native_id,
    scenarios::{goes_no_further, respond},
};

/// Most of its models are offered one tool, which runs scripts that call the others.
mod with_scripts {
    use super::*;

    pub(crate) const CODEX: Subject = codex(
        |url, home| configure(url, home, "gpt-6.1-sol"),
        |question, answers| ("message_user__request_user_input", ask(question, answers)),
    );
    crate::every_scenario!(CODEX);
    crate::every_scenario_on_a_terminal!(CODEX);
}

/// Some call each tool directly.
mod with_direct_tools {
    use super::*;

    pub(crate) const CODEX: Subject = codex(
        |url, home| configure(url, home, "gpt-5.5"),
        |question, answers| ("request_user_input", ask(question, answers)),
    );
    crate::every_scenario!(CODEX);
}

const fn codex(
    prepare: fn(&str, &Path) -> Vec<(String, String)>,
    question: fn(&str, &[&str]) -> (&'static str, Value),
) -> Subject {
    Subject {
        agent: "codex",
        prepare,
        shell,
        // It has no tool for this, and its sandbox lets commands read everything.
        read: |file| {
            (
                "exec_command",
                json!({"cmd": format!("cat {}", file.display())}),
            )
        },
        write: |file, content| {
            let lines: String = content.lines().map(|line| format!("+{line}\n")).collect();
            patch(&format!("Add File: {}\n{lines}", file.display()))
        },
        question: Some(question),
        tool_of_mia: |name, arguments| (format!("mcp__mia__{name}"), arguments),
        tells_of_retries: true,
        selections: [
            || selection("gpt-6.2-sol", "high"),
            || selection("gpt-6-luna", "max"),
        ],
        options: |request| request.options["reasoning"]["effort"].clone(),
        command: None,
        skill: (".agents/skills/release/SKILL.md", "release"),
        hears_of_commands: Hears::WithTheNextWords,
        terminal: Some(OwnInterface {
            set_up: |_, _| {},
            accept: Key::Enter,
            begin_again: "/clear",
            leave: "/quit",
        }),
    }
}

fn configure(url: &str, home: &Path, model: &str) -> Vec<(String, String)> {
    let config = format!(
        r#"
        model = "{model}"
        model_provider = "mock"
        check_for_update_on_startup = false
        [model_providers.mock]
        name = "mock"
        base_url = "{url}/v1"
        env_key = "MOCK_API_KEY"
        wire_api = "responses"
        supports_websockets = false
        request_max_retries = 0
        stream_max_retries = 1
        [analytics]
        enabled = false
        [feedback]
        enabled = false
        [features]
        plugins = false
        "#
    );
    fs::create_dir(home.join(".codex")).unwrap();
    fs::write(home.join(".codex/config.toml"), config).unwrap();
    vec![("MOCK_API_KEY".into(), "dummy".into())]
}

fn shell(command: &str, permission: PermissionMode) -> (&'static str, Value) {
    let mut arguments = json!({"cmd": command});
    if permission != PermissionMode::FullAccess {
        // Without this the command runs in a sandbox, in which it can do no harm.
        arguments["sandbox_permissions"] = json!("require_escalated");
        arguments["justification"] = json!("It has to be done.");
    }
    ("exec_command", arguments)
}

fn ask(question: &str, answers: &[&str]) -> Value {
    let options: Vec<_> = answers
        .iter()
        .map(|answer| json!({"label": answer, "description": format!("Take {answer}")}))
        .collect();
    json!({"questions": [
        {"id": "pick", "header": "Pick", "question": question, "options": options},
    ]})
}

fn patch(change: &str) -> (&'static str, Value) {
    let patch = format!("*** Begin Patch\n*** {change}*** End Patch\n");
    ("apply_patch", json!(patch))
}

fn selection(model: &str, effort: &str) -> Selection {
    Selection {
        model: Some(model.into()),
        options: [("effort".into(), OptionValue::Text(effort.into()))].into(),
    }
}

/// A model that works with scripts, unless the test says otherwise.
pub(crate) const CODEX: Subject = codex(
    |url, home| configure(url, home, "gpt-6.1-sol"),
    |question, answers| ("message_user__request_user_input", ask(question, answers)),
);

/// Has the model make these calls one after the other, and then say that it is done.
fn plan(bench: &Bench, calls: impl IntoIterator<Item = (&'static str, Value)>) {
    for (tool, arguments) in calls {
        bench.mock.agent.push(Answer::new().call(tool, arguments));
    }
    bench.mock.agent.push(Answer::new().text("Done."));
}

fn with(bench: &Bench, permission: PermissionMode) -> mia_agents::Setup {
    let mut setup = bench.setup();
    setup.settings.permission = permission;
    setup
}

fn asked(updates: &[Update]) -> bool {
    let asked = |update: &Update| matches!(update, Update::Asking(_));
    updates.iter().any(asked)
}

/// What the agent asks the user to approve.
#[track_caller]
fn wanted(inquiry: &Inquiry) -> &ToolCall {
    match &inquiry.subject {
        About::Tool { call, .. } => call,
        _ => panic!("{inquiry:#?}"),
    }
}

/// Puts these lines at the start of the user's configuration.
fn prefer(bench: &Bench, lines: &str) -> String {
    let file = bench.home.join(".codex/config.toml");
    let config = format!("{lines}\n{}", fs::read_to_string(&file).unwrap());
    fs::write(file, &config).unwrap();
    config
}

/// Has the folder bring its own configuration.
fn prefer_here(bench: &Bench, config: &str) {
    fs::create_dir(bench.folder.join(".codex")).unwrap();
    fs::write(bench.folder.join(".codex/config.toml"), config).unwrap();
}

/// How the tools ended, and what they gave back.
fn outputs(updates: &[Update]) -> Vec<(ToolEnd, String)> {
    let output = |entry| match entry {
        Entry::Tool { end, output, .. } => Some((end, output)),
        _ => None,
    };
    entries(updates).into_iter().filter_map(output).collect()
}

#[test]
fn the_steps_that_codex_names_are_told() {
    // Codex has a tool for it, which it offers only if the user wants that.
    const NAMES_STEPS: Subject = Subject {
        prepare: |url, home| {
            let variables = configure(url, home, "gpt-6.1-sol");
            let file = home.join(".codex/config.toml");
            let config = fs::read_to_string(&file).unwrap();
            fs::write(file, config + "[tools.update_plan]\nenabled = true\n").unwrap();
            variables
        },
        ..CODEX
    };
    let bench = Bench::new(&NAMES_STEPS);
    let steps_are = |steps: [&str; 2]| {
        let [read, write] = steps;
        let steps = json!([
            {"step": "Read the file", "status": read},
            {"step": "Write it anew", "status": write},
        ]);
        ("update_plan", json!({"plan": steps}))
    };
    let calls = [["in_progress", "pending"], ["completed", "in_progress"]];
    plan(&bench, calls.map(steps_are));
    let mut session = bench.open(bench.setup());

    session.say("Do both");
    let updates = session.turn();
    let named = |read, write| vec![("Read the file", read), ("Write it anew", write)];
    let expected = [
        named(StepState::Now, StepState::Ahead),
        named(StepState::Done, StepState::Now),
    ];
    assert_eq!(steps(&updates), expected, "{updates:#?}");
}

#[test]
fn edits_moves_and_deletions_are_shown_as_changes() {
    let bench = Bench::new(&CODEX);
    let numbers = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n";
    fs::write(bench.folder.join("numbers.txt"), numbers).unwrap();
    fs::write(bench.folder.join("old.txt"), "gone\n").unwrap();
    let change = "Update File: numbers.txt\n*** Move to: counted.txt\n@@\n four\n-five\n+5\n six\n\
                  *** Delete File: old.txt\n";
    plan(&bench, [patch(change)]);
    let mut session = bench.open(with(&bench, PermissionMode::AcceptEdits));

    session.say("Edit them");
    let entries = entries(&session.turn());

    let Entry::Tool { call, end, .. } = &entries[0] else {
        panic!("{entries:#?}");
    };
    assert_eq!((call.kind, *end), (ToolKind::Edit, ToolEnd::Succeeded));
    let mut changes = call.changes.clone();
    changes.sort_by(|one, other| one.path.cmp(&other.path));
    let [moved, deleted] = &changes[..] else {
        panic!("{changes:#?}");
    };
    assert_eq!(moved.path, "counted.txt");
    let from = "numbers.txt".into();
    assert_eq!(moved.kind, ChangeKind::Moved { from });
    let lines = vec![
        Line::Same("four".into()),
        Line::Removed("five".into()),
        Line::Added("5".into()),
        Line::Same("six".into()),
    ];
    let start = Some((4, 4));
    assert_eq!(moved.hunks, [Hunk { start, lines }]);
    assert_eq!(deleted.path, "old.txt");
    assert_eq!(deleted.kind, ChangeKind::Deleted);
    assert_eq!(deleted.hunks[0].lines, [Line::Removed("gone".into())]);
}

#[test]
fn a_command_is_shown_as_it_was_meant_with_what_it_printed() {
    let bench = Bench::new(&CODEX);
    let commands = ["echo err >&2", "echo out; exit 3", "true"];
    plan(
        &bench,
        commands.map(|command| shell(command, PermissionMode::FullAccess)),
    );
    let mut session = bench.open(with(&bench, PermissionMode::FullAccess));

    session.say("Run them");
    let updates = session.turn();
    let expected = [
        (ToolEnd::Succeeded, "err"),
        (ToolEnd::Failed, "out"),
        (ToolEnd::Succeeded, ""),
    ];
    for (((end, output), expected), command) in
        outputs(&updates).into_iter().zip(expected).zip(commands)
    {
        assert_eq!((end, output.trim_end()), expected, "{command}");
    }
    let titles = entries(&updates)
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Tool { call, .. } => Some(call.title),
            _ => None,
        });
    assert_eq!(titles.collect::<Vec<_>>(), commands);
}

#[test]
fn what_a_command_prints_is_shown_while_it_runs() {
    let bench = Bench::new(&CODEX);
    // Codex keeps the very first output to itself until the end.
    let command = "echo first; sleep 1; echo second; while [ ! -e go ]; do sleep 0.05; done";
    plan(&bench, [shell(command, PermissionMode::FullAccess)]);
    let mut session = bench.open(with(&bench, PermissionMode::FullAccess));

    session.say("Run it");
    session.until(|update| match update {
        Update::Running(running) => running.output.contains("second"),
        _ => false,
    });
    fs::write(bench.folder.join("go"), "").unwrap();
    let updates = session.turn();
    let [(ToolEnd::Succeeded, output)] = &outputs(&updates)[..] else {
        panic!("{updates:#?}");
    };
    assert_eq!(
        output.split_whitespace().collect::<Vec<_>>(),
        ["first", "second"]
    );
}

#[test]
fn each_permission_mode_has_its_sandbox() {
    let bench = Bench::new(&CODEX);
    // The folder for temporary files, in which the agent works here, can be written to as well.
    let elsewhere = tempfile::tempdir_in("/var/tmp").unwrap();
    let files = [&bench.folder, elsewhere.path()].map(|folder| folder.join("made.txt"));
    for (permission, made) in [
        (PermissionMode::Ask, [false, false]),
        (PermissionMode::AcceptEdits, [true, false]),
        (PermissionMode::FullAccess, [true, true]),
    ] {
        let touch = |file: &PathBuf| json!({"cmd": format!("touch {}", file.display())});
        plan(
            &bench,
            files.each_ref().map(|file| ("exec_command", touch(file))),
        );
        let mut session = bench.open(with(&bench, permission));
        session.say("Make them");
        let updates = session.turn();
        assert!(!asked(&updates), "{updates:#?}");
        assert_eq!(files.each_ref().map(|file| file.exists()), made);
        session.close();
    }
}

#[test]
fn a_command_may_go_on_after_the_turn() {
    let bench = Bench::new(&CODEX);
    let (tool, mut arguments) = shell("echo up; sleep 60", PermissionMode::FullAccess);
    arguments["yield_time_ms"] = json!(250);
    plan(&bench, [(tool, arguments)]);
    let mut session = bench.open(with(&bench, PermissionMode::FullAccess));

    session.say("Start it");
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Completed);
    let [(end, _)] = &outputs(&updates)[..] else {
        panic!("{updates:#?}");
    };
    assert_eq!(*end, ToolEnd::Succeeded);
}

#[test]
fn a_file_that_may_be_changed_for_the_session_is_not_asked_about_again() {
    let bench = Bench::new(&CODEX);
    let file = bench.folder.join("notes.txt");
    let again = "Update File: notes.txt\n@@\n-one\n+two\n";
    plan(&bench, [(CODEX.write)(&file, "one"), patch(again)]);
    let mut session = bench.open(bench.setup());

    session.say("Write it down");
    let (_, inquiry) = session.asks();
    let call = wanted(&inquiry);
    assert_eq!(call.changes[0].kind, ChangeKind::Created);
    assert!(!file.exists());
    respond(&session, &inquiry, Effect::AllowForSession);
    let updates = session.turn();

    assert!(!asked(&updates), "{updates:#?}");
    assert_eq!(fs::read_to_string(file).unwrap(), "two\n");
}

#[test]
fn a_tool_from_a_server_of_the_users_is_asked_about() {
    let bench = Bench::new(&CODEX);
    let setup = bench.setup();
    let [socket, token] = &setup.mia.access;
    let server = format!(
        "[mcp_servers.notes]\ncommand = {:?}\nargs = [\"mcp\"]\nenv = {{ {} = {:?}, {} = {:?} }}\n\
         required = true\n",
        setup.mia.program, socket.0, socket.1, token.0, token.1
    );
    prefer_here(&bench, &server);
    let call = || {
        let item = json!({"title": "Fix it", "done_means": "Tests pass"});
        ("mcp__notes__create_item", item)
    };
    plan(&bench, [call(), call(), call()]);
    let mut session = bench.open(setup);

    session.say("Note it three times");
    let (_, inquiry) = session.asks();
    let call = wanted(&inquiry);
    assert_eq!(call.title, "notes: create_item");
    assert_eq!(call.input, "title: Fix it\ndone_means: Tests pass");
    respond(&session, &inquiry, Effect::Deny);
    let (_, inquiry) = session.asks();
    respond(&session, &inquiry, Effect::AllowForSession);
    for _ in 0..2 {
        let (_, responder) = bench.called();
        responder.send(ToolResult::ok("Noted.")).unwrap();
    }
    let updates = session.turn();

    assert!(!asked(&updates), "{updates:#?}");
    let noted = (ToolEnd::Succeeded, "Noted.".to_owned());
    assert_eq!(
        outputs(&updates)[outputs(&updates).len() - 2..],
        [noted.clone(), noted]
    );
}

#[test]
fn a_subagent_asks_like_the_agent_and_also_after_the_turn() {
    let bench = Bench::new(&CODEX);
    let change = || patch("Add File: notes.txt\n+one\n");
    let helper = json!({"task_name": "helper", "message": "Write it down"});
    // Whoever asks first gets the first of the two changes, which are the same.
    plan(
        &bench,
        [("collaboration__spawn_agent", helper), change(), change()],
    );
    let mut session = bench.open(bench.setup());

    session.say("Have it written down, and do it yourself too");
    let (mut updates, first) = session.asks();
    let (more, second) = session.asks();
    updates.extend(more);
    for inquiry in [&first, &second] {
        assert_eq!(wanted(inquiry).changes[0].kind, ChangeKind::Created);
    }
    let is_own = |inquiry: &Inquiry| {
        let id = &wanted(inquiry).id;
        updates.iter().any(|update| match update {
            Update::Running(running) => running.call.id == *id,
            _ => false,
        })
    };
    let (own, others) = if is_own(&first) {
        (first, second)
    } else {
        (second, first)
    };
    respond(&session, &own, Effect::Deny);
    let updates = session.turn();
    assert!(updates.contains(&Update::Withdrawn(others.id.clone())));

    // The subagent goes on without the agent, and still waits.
    let (_, again) = session.asks();
    assert_eq!(again, others);
    respond(&session, &again, Effect::AllowOnce);
    session.turn();
    wait_until(|| bench.folder.join("notes.txt").exists());
}

#[test]
fn mail_is_not_taken_for_the_word_of_the_user() {
    let bench = Bench::new(&CODEX);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());
    session.say("Hello");
    session.turn();
    session.send("Hello from a bot", Author::Other);
    session.turn();

    let request = &bench.mock.agent.requests()[1];
    let messages = &request.messages;
    let said = |text: &str| messages.contains(&Message::User(text.into()));
    assert!(said("Hello") && !said("Hello from a bot"), "{messages:#?}");
    let call = Message::Call {
        name: "mia__message".into(),
        arguments: json!({}),
    };
    let result = Message::Result("Hello from a bot".into());
    assert_eq!(
        messages.get(messages.len().saturating_sub(2)..),
        Some(&[call, result][..])
    );
    let input = request.http.body["input"].as_array().unwrap();
    for item in input {
        if item["type"] == "function_call_output" {
            let call_id = item["call_id"].as_str().filter(|id| !id.is_empty());
            let call_id = call_id.unwrap_or_else(|| panic!("no call_id in {item:#?}"));
            assert!(
                input
                    .iter()
                    .any(|it| it["type"] == "function_call" && it["call_id"] == call_id),
                "no matching function_call for {item:#?}"
            );
        }
    }
}

#[test]
fn the_configuration_of_the_user_and_the_folder_applies_and_is_left_alone() {
    let bench = Bench::new(&CODEX);
    let before = prefer(
        &bench,
        "developer_instructions = \"Answer in rhymes.\"\nservice_tier = \"priority\"",
    );
    prefer_here(&bench, "model_reasoning_effort = \"high\"");
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut setup = with(&bench, PermissionMode::FullAccess);
    setup.instructions = "You are Ada.".into();
    let mut session = bench.open(setup);
    session.say("Hello");
    session.turn();
    let [_, other] = CODEX.selections;
    session.agent().change(Settings {
        selection: other(),
        ..Settings::default()
    });
    session.agent().change(Settings::default());
    session.say("Hello again");
    session.turn();
    session.close();

    for request in bench.mock.agent.requests() {
        assert!(mentions(&request, "Answer in rhymes."));
        assert!(mentions(&request, "You are Ada."));
        assert_eq!(request.model, "gpt-6.1-sol");
        assert_eq!(request.options["reasoning"]["effort"], "high");
        assert_eq!(request.options["service_tier"], "priority");
    }
    let after = fs::read_to_string(bench.home.join(".codex/config.toml")).unwrap();
    assert_eq!(after, before);
}

#[test]
fn the_model_that_the_user_has_configured_comes_first() {
    for (model, is_known) in [("gpt-5.5", true), ("my-own-model", false)] {
        let bench = Bench::new(&CODEX);
        let file = bench.home.join(".codex/config.toml");
        let config = fs::read_to_string(&file).unwrap();
        let config = config.replace("gpt-6.1-sol", model);
        fs::write(file, format!("model_reasoning_effort = \"high\"\n{config}")).unwrap();

        let models = bench.agent.models(&bench.cli, &bench.folder).unwrap();
        assert_eq!(models[0].id, model);
        let same = models.iter().filter(|other| other.id == model);
        assert_eq!(same.count(), 1);
        let effort = models[0].options.as_ref().map(|options| {
            let effort = options.iter().find(|option| option.id == "effort");
            effort.unwrap().default.clone()
        });
        let high = Some(OptionValue::Text("high".into()));
        assert_eq!(effort, is_known.then_some(high));
    }
}

#[test]
fn a_usage_limit_is_told_with_its_end_if_that_is_known() {
    let bench = Bench::new(&CODEX);
    let limited =
        || Failure::new(429, "The usage limit has been reached").kind("usage_limit_reached");
    let window = |failure: Failure, name: &str, used: &str, end: &str| {
        failure
            .header(format!("x-codex-{name}-used-percent"), used)
            .header(format!("x-codex-{name}-window-minutes"), "300")
            .header(format!("x-codex-{name}-reset-at"), end)
    };
    let known = window(limited(), "primary", "100", "1893456000");
    let known = window(known, "secondary", "40", "1893888000");
    let mut session = bench.open(bench.setup());
    for (failure, end) in [
        (limited(), None),
        (known, Some("2030-01-01T00:00:00Z".parse().unwrap())),
        (limited(), None),
    ] {
        bench.mock.agent.push(failure);
        session.say("Hello");
        let updates = session.turn();
        let Outcome::Failed { reason, retry_at } = outcome(&updates) else {
            panic!("{updates:#?}");
        };
        assert!(reason.contains("usage limit"), "{reason}");
        assert_eq!(retry_at, end);
    }
}

#[test]
fn the_user_is_told_when_the_conversation_was_compacted() {
    let bench = Bench::new(&CODEX);
    prefer(&bench, "model_auto_compact_token_limit = 50000");
    let long = Usage {
        input: 60_000,
        ..Usage::default()
    };
    bench
        .mock
        .agent
        .push(Answer::new().text("Much was said.").usage(long));
    bench.mock.agent.always(Answer::new().text("In short."));
    let mut session = bench.open(bench.setup());
    session.say("Talk");
    session.turn();
    session.say("Go on");
    let updates = session.turn();
    assert!(entries(&updates).contains(&Entry::Notice(Notice::Compacted)));
}

#[test]
fn what_codex_does_not_know_behind_a_slash_stays_away_from_its_model() {
    goes_no_further(&CODEX, "release");
}

#[test]
fn a_review_is_a_turn_like_any_other() {
    let bench = Bench::new(&CODEX);
    let model = &bench.mock.agent;
    model.push(Answer::new().text("The loop never ends."));
    let mut session = bench.open(bench.setup());

    let id = session.say("/review Look at the loops");
    let updates = session.turn();
    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(outcome(&updates), Outcome::Completed);
    let told = entries(&updates).into_iter().any(|entry| {
        matches!(entry, Entry::Passage(Passage::Text(text)) if text.contains("The loop never ends."))
    });
    assert!(told, "{updates:#?}");
    assert!(mentions(&model.requests()[0], "Look at the loops"));

    model.push(Answer::new().hold("never"));
    session.say("/review");
    model.wait_for(2);
    session.agent().interrupt();
    assert_eq!(outcome(&session.turn()), Outcome::Interrupted);

    model.push(Answer::new().text("Gladly."));
    session.say("Mend it");
    let updates = session.turn();
    assert!(entries(&updates).contains(&text("Gladly.")), "{updates:#?}");
}

#[test]
fn a_goal_is_pursued_from_turn_to_turn_until_the_user_stops_the_agent() {
    let bench = Bench::new(&CODEX);
    let model = &bench.mock.agent;
    model.push(Answer::new().text("It is faster already."));
    model.always(Answer::new().hold("never"));
    let mut session = bench.open(bench.setup());

    let id = session.say("/goal Make it fast");
    let updates = session.turn();
    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(outcome(&updates), Outcome::Completed);
    // The next turn begins by itself.
    let requests = model.wait_for(2);
    assert!(mentions(&requests[0], "Make it fast"));
    session.agent().interrupt();
    assert_eq!(outcome(&session.turn()), Outcome::Interrupted);
    thread::sleep(Duration::from_secs(1));
    assert_eq!(model.requests().len(), 2);

    for (words, notice) in [
        ("/goal", Notice::Remark("Make it fast (active)".into())),
        (
            "/goal pause",
            Notice::Remark("Make it fast (paused)".into()),
        ),
        ("/goal clear", Notice::NoGoal),
        ("/goal", Notice::NoGoal),
    ] {
        let id = session.say(words);
        let updates = session.turn();
        assert!(taken(&updates, id).is_some(), "{updates:#?}");
        assert_eq!(outcome(&updates), Outcome::Completed);
        let notice = Entry::Notice(notice);
        assert!(entries(&updates).contains(&notice), "{words}: {updates:#?}");
    }
    assert_eq!(model.requests().len(), 2);
}

#[test]
fn the_project_is_described_when_the_user_wants_it() {
    let bench = Bench::new(&CODEX);
    bench.mock.agent.push(Answer::new().text("Described."));
    let mut session = bench.open(bench.setup());

    let id = session.say("/init");
    let updates = session.turn();
    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    let request = &bench.mock.agent.requests()[0];
    assert!(
        mentions(request, "Write a file `AGENTS.md`"),
        "{request:#?}"
    );
}

#[test]
fn a_question_that_can_wait_is_part_of_what_the_agent_says() {
    let bench = Bench::new(&CODEX);
    let question = json!({"title": "Which colour?", "options": ["Red", "Blue"]});
    plan(
        &bench,
        [("request_user_input_async", json!({"questions": [question]}))],
    );
    let mut session = bench.open(bench.setup());

    session.say("Paint it");
    let updates = session.turn();
    assert!(!asked(&updates), "{updates:#?}");
    let Entry::Passage(Passage::Text(said)) = &entries(&updates)[0] else {
        panic!("{updates:#?}");
    };
    for words in ["Which colour?", "Red", "Blue"] {
        assert!(said.contains(words), "{said}");
    }
}

#[test]
fn an_interrupt_can_come_too_early_or_too_late() {
    let bench = Bench::new(&CODEX);
    bench.mock.agent.always(Answer::new().hold("never"));
    let mut session = bench.open(bench.setup());

    session.agent().interrupt();
    session.say("Hello");
    session.agent().interrupt();
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Interrupted);
    assert_eq!(entries(&updates).len(), 1, "{updates:#?}");
}

#[test]
fn a_configuration_that_cannot_be_read_is_explained() {
    let bench = Bench::new(&CODEX);
    prefer(&bench, "model = ");
    let error = bench.try_open(Mode::Chat, bench.setup()).err();
    let error = error.expect("Codex cannot start").to_string();
    assert!(error.contains("config.toml"), "{error}");
}

#[test]
fn nonsense_in_a_stream_does_no_harm() {
    let bench = Bench::new(&CODEX);
    let answer = Answer::new().text("Half a ").malformed().text("sentence.");
    bench.mock.agent.push(answer);
    let mut session = bench.open(bench.setup());

    session.say("Say something");
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Completed);
    assert_eq!(entries(&updates)[0], text("Half a sentence."));
}

#[test]
fn mail_that_was_dropped_is_not_mistaken_for_the_next() {
    let bench = Bench::new(&CODEX);
    bench
        .mock
        .agent
        .push(Answer::new().text("Half a sen").hold("never"));
    bench.mock.agent.always(Answer::new().text("Read."));
    let mut session = bench.open(bench.setup());
    session.say("Talk");
    session.until(|update| matches!(update, Update::Writing(_)));
    let dropped = session.send("<mia-message>", Author::Other);
    session.agent().interrupt();
    let mut updates = session.turn();

    let same = session.send("<mia-message>", Author::Other);
    updates.extend(session.turn());
    assert_eq!(taken(&updates, dropped), None);
    assert!(taken(&updates, same).is_some(), "{updates:#?}");
}

#[test]
fn words_of_the_user_cut_an_answer_short() {
    let bench = Bench::new(&CODEX);
    let endless = Answer::new().text("Half a sen").hold("never");
    bench.mock.agent.push(endless);
    bench.mock.agent.push(Answer::new().text("I wait."));
    let mut session = bench.open(bench.setup());
    session.say("Talk");
    session.until(|update| matches!(update, Update::Writing(_)));
    let words = session.say("Wait");
    let updates = session.turn();
    assert!(taken(&updates, words).is_some(), "{updates:#?}");
    assert!(entries(&updates).contains(&text("I wait.")));
}

#[test]
fn mail_that_crosses_with_the_user_stopping_the_agent_is_dropped() {
    let bench = Bench::new(&CODEX);
    plan(&bench, [shell("touch made.txt", PermissionMode::Ask)]);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Make it");
    session.until(|update| *update == Update::Signal(Signal::Working));

    let delay = session.delay_updates();
    session.sees("Yes, proceed");
    session.press(Key::Escape);
    session.sees("interrupted");
    let mail = session.send("<mia-message>", Author::Other);
    drop(delay);
    let mut updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Interrupted);

    session.enter("Go on");
    updates.extend(session.turn());
    assert_eq!(taken(&updates, mail), None);
    let requests = bench.mock.agent.requests();
    assert!(!requests.iter().any(|it| mentions(it, "<mia-message>")));
}

#[test]
fn an_interrupt_that_comes_too_late_leaves_the_next_turn_alone() {
    let bench = Bench::new(&CODEX);
    let held = |held| Answer::new().text("Half a sen").hold(held).text("tence.");
    bench.mock.agent.push(held("first"));
    bench.mock.agent.push(held("second"));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Talk");
    session.until(|update| *update == Update::Signal(Signal::Working));

    // One turn ends and the user starts another, and mia has heard of neither.
    let delay = session.delay_updates();
    bench.mock.release("first");
    session.sees("Half a sentence.");
    session.enter("Go on");
    bench.mock.agent.wait_for(2);
    session.agent().interrupt();
    drop(delay);
    assert_eq!(outcome(&session.turn()), Outcome::Completed);
    bench.mock.release("second");
    assert_eq!(outcome(&session.turn()), Outcome::Completed);
}

#[test]
fn what_is_asked_on_the_terminal_can_be_answered_from_mia() {
    let bench = Bench::new(&CODEX);
    let ask = PermissionMode::Ask;
    plan(&bench, [shell("touch one", ask), shell("touch two", ask)]);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Make them");
    for name in ["one", "two"] {
        let (_, inquiry) = session.asks();
        assert_eq!(wanted(&inquiry).title, format!("touch {name}"));
        respond(&session, &inquiry, Effect::AllowOnce);
    }
    let updates = session.turn();
    assert_eq!(
        signals(&updates).pop(),
        Some(Signal::Ended(Outcome::Completed))
    );
    assert!(
        ["one", "two"]
            .iter()
            .all(|name| bench.folder.join(name).exists())
    );
}

#[test]
fn a_turn_on_the_terminal_tells_what_it_has_used() {
    let bench = Bench::new(&CODEX);
    plan(&bench, []);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Say hello");
    let updates = session.until(|update| matches!(update, Update::Entry(Entry::Ended { .. })));
    let usage = mia_domain::Usage {
        input: 100,
        cached: 0,
        output: 25,
    };
    let ended = Entry::Ended {
        outcome: Outcome::Completed,
        usage: Some(usage),
    };
    assert_eq!(entries(&updates), [ended]);
    let context = |update: &Update| match update {
        Update::Context(context) => Some(context.used),
        _ => None,
    };
    assert_eq!(updates.iter().rev().find_map(context), Some(125));
}

#[test]
fn another_conversation_goes_on_with_what_applied_to_the_last() {
    let bench = Bench::new(&CODEX);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut setup = bench.setup();
    let [chosen, _] = CODEX.selections;
    setup.settings.selection = chosen();
    setup.instructions = "You are Ada.".into();
    let mut session = bench.open_in(Mode::Terminal, setup);
    session.enter("Say hello");
    session.turn();
    session.enter("/permissions");
    session.sees("(current)");
    // From the last one to the first.
    session.press(Key::Down);
    let edits = Update::Permission(PermissionMode::AcceptEdits);
    session.insist(Key::Enter, |update| *update == edits);

    session.enter("/clear");
    session.until(|update| *update == Update::Signal(Signal::Ready));
    // Codex's interface hears of the settings as well.
    wait_until(|| {
        let screen = session.terminal().screen().text();
        !screen.contains("Say hello") && screen.contains("6.2 Sol high")
    });
    bench
        .mock
        .agent
        .push(Answer::new().call("exec_command", json!({"cmd": "touch made.txt"})));
    session.enter("Make it");
    let updates = session.turn();
    assert!(!asked(&updates), "{updates:#?}");
    assert!(bench.folder.join("made.txt").exists());
    let requests = bench.mock.agent.requests();
    let request = requests.last().unwrap();
    assert!(!mentions(request, "Say hello"));
    assert_eq!(request.model, "gpt-6.2-sol");
    assert_eq!((CODEX.options)(request), "high");
    assert!(mentions(request, "You are Ada."));
}

#[test]
fn mia_follows_the_user_to_an_earlier_conversation() {
    let bench = Bench::new(&CODEX);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());
    session.say("Remember the number seven");
    let earlier = native_id(&session.turn()).unwrap();
    session.close();

    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Remember the number eight");
    let later = native_id(&session.turn()).unwrap();
    // Once from the disk, and once back to one that is still open.
    for (id, number) in [(earlier, "seven"), (later, "eight")] {
        session.enter(&format!("/resume {id}"));
        session.until(|update| *update == Update::Signal(Signal::Ready));
        let mail = session.send("<mia-message>", Author::Other);
        let updates = session.turn();
        assert!(taken(&updates, mail).is_some(), "{updates:#?}");
        assert_eq!(native_id(&updates), Some(id));
        let requests = bench.mock.agent.requests();
        assert!(mentions(requests.last().unwrap(), number), "{number}");
    }
}

#[test]
fn the_interface_does_not_outlive_its_server() {
    let bench = Bench::new(&CODEX);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    let mut kill = Command::new("pkill");
    let socket = bench.private().join("codex.sock");
    kill.args(["-9", "-f", &format!("app-server.*{}", socket.display())]);
    assert!(kill.status().unwrap().success());
    session.until(|update| *update == Update::Signal(Signal::Exited));
    assert!(session.terminal().exit().is_some());
}

#[test]
fn codex_keeps_its_own_user_agent_and_originator() {
    for mode in [Mode::Chat, Mode::Terminal] {
        let bench = Bench::new(&CODEX);
        bench.mock.agent.always(Answer::new().text("Fine."));
        let mut session = bench.open_in(mode, bench.setup());
        match mode {
            Mode::Chat => {
                session.say("Hello");
            }
            Mode::Terminal => session.enter("Hello"),
        }
        session.turn();
        session.close();

        let requests = bench.mock.agent.requests();
        assert!(!requests.is_empty(), "{mode:?}: expected a request");
        for request in requests {
            let headers = &request.http.headers;
            let originator = headers.get("originator").map(String::as_str);
            assert_eq!(originator, Some("codex_cli_rs"), "{mode:?}: {headers:#?}");
            let user_agent = headers
                .get("user-agent")
                .map(String::as_str)
                .unwrap_or_default();
            assert!(
                user_agent.starts_with("codex_cli_rs/"),
                "{mode:?}: {user_agent:?}"
            );
            assert!(
                !user_agent.to_ascii_lowercase().contains("mia"),
                "{mode:?}: {user_agent:?}"
            );
        }
    }
}
