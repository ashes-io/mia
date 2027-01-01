//! Claude Code.

use std::fs;

use jiff::Timestamp;
use mia_agents::Author;
use mia_domain::{
    Dialog, Effect, Entry, Line, Mode, Notice, OptionValue, Outcome, Passage, PermissionMode,
    Selection, Signal, StepState, Subject as About, ToolEnd, Update,
};
use mia_terminal::{Key, KeyPress};
use mock_api::{Answer, Failure};
use serde_json::json;

use crate::{
    bench::*,
    on_terminal::{begin, native_id},
    scenarios::{self, offers, respond},
};

pub(crate) const CLAUDE: Subject = Subject {
    agent: "claude",
    prepare: |url, _| {
        [
            ("ANTHROPIC_BASE_URL", url),
            ("ANTHROPIC_API_KEY", "dummy"),
            ("CLAUDE_CODE_MAX_RETRIES", "1"),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
            ("CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL", "1"),
        ]
        .map(|(name, value)| (name.into(), value.into()))
        .into()
    },
    shell: |command, _| ("Bash", json!({"command": command, "description": "Do it"})),
    read: |file| ("Read", json!({"file_path": file})),
    write: |file, content| ("Write", json!({"file_path": file, "content": content})),
    question: Some(|question, answers| {
        let options: Vec<_> = answers
            .iter()
            .map(|answer| json!({"label": answer, "description": format!("Take {answer}")}))
            .collect();
        let question = json!({"question": question, "header": "Pick", "options": options, "multiSelect": false});
        ("AskUserQuestion", json!({"questions": [question]}))
    }),
    tool_of_mia: |name, arguments| (format!("mcp__mia__{name}"), arguments),
    tells_of_retries: true,
    selections: [|| selection("sonnet", "low"), || selection("opus", "max")],
    options: |request| request.options["output_config"]["effort"].clone(),
    command: Some(".claude/commands/release.md"),
    skill: (".claude/skills/release/SKILL.md", "release"),
    hears_of_commands: Hears::AtOnce,
    terminal: Some(OwnInterface {
        set_up: |home, folder| {
            let config = json!({
                "hasCompletedOnboarding": true,
                "customApiKeyResponses": {"approved": ["dummy"]},
                "projects": {folder.to_str().unwrap(): {"hasTrustDialogAccepted": true}},
            });
            fs::write(home.join(".claude.json"), config.to_string()).unwrap();
        },
        accept: Key::Enter,
        begin_again: "/clear",
        leave: "/exit",
    }),
};

fn selection(model: &str, effort: &str) -> Selection {
    Selection {
        model: Some(model.into()),
        options: [("effortLevel".into(), OptionValue::Text(effort.into()))].into(),
    }
}

crate::every_scenario!(CLAUDE);
crate::every_scenario_on_a_terminal!(CLAUDE);

#[test]
fn a_file_that_the_user_names_is_read() {
    scenarios::a_file_that_the_user_names_is_read(&CLAUDE);
}

#[test]
fn a_provider_hears_of_mia_where_it_takes_the_place_of_the_interface() {
    for (mode, name) in [(Mode::Chat, "mia"), (Mode::Terminal, "cli")] {
        for headers in scenarios::headers_of_a_turn(&Bench::new(&CLAUDE), mode) {
            let agent = &headers["user-agent"];
            assert!(agent.ends_with(&format!("(external, {name})")), "{agent}");
        }
    }
}

#[test]
fn a_subagent_that_the_user_names_is_to_do_it() {
    let bench = Bench::new(&CLAUDE);
    bench.mock.agent.push(Answer::new().text("Found."));
    let mut session = bench.try_open(Mode::Chat, bench.setup()).unwrap();
    session.until(|update| offers(update, r#"@"Explore (agent)""#));

    session.say(r#"@"Explore (agent)" find the tests"#);
    session.turn();
    let request = &bench.mock.agent.requests()[0];
    assert!(mentions(request, "invoke the agent"), "{request:#?}");
}

#[test]
fn what_is_said_while_the_users_command_runs_is_read_after_it() {
    let bench = Bench::new(&CLAUDE);
    bench.mock.agent.always(Answer::new().text("I see."));
    let mut session = bench.open(bench.setup());

    session.run("sleep 0.5; echo '<done>' >&2");
    let words = session.say("And now?");
    let updates = session.until(|update| *update == Update::Taken(words));
    let ran = |entry: &Entry| {
        matches!(
            entry,
            Entry::Tool {
                end: ToolEnd::Succeeded,
                ..
            }
        )
    };
    assert!(entries(&updates).iter().any(ran), "{updates:#?}");
    let told = "<bash-stdout></bash-stdout><bash-stderr>&lt;done&gt;</bash-stderr>";
    let request = &bench.mock.agent.wait_for(1)[0];
    assert!(mentions(request, told), "{request:#?}");
}

#[test]
fn a_command_that_leaves_the_model_alone_tells_its_answer() {
    let bench = Bench::new(&CLAUDE);
    let mut session = bench.open(bench.setup());

    let id = session.say("/context");
    let updates = session.turn();
    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(outcome(&updates), Outcome::Completed);
    let told = entries(&updates).into_iter().any(|entry| {
        matches!(entry, Entry::Passage(Passage::Text(text)) if text.contains("Context Usage"))
    });
    assert!(told, "{updates:#?}");
    assert!(bench.mock.agent.requests().is_empty());
}

#[test]
fn the_steps_that_claude_code_names_are_told() {
    let mut bench = Bench::new(&CLAUDE);
    // Only some models have the tools for this by themselves.
    let tools = ("CLAUDE_CODE_ENABLE_TODO_TOOLS".into(), "1".into());
    bench.cli.environment.push(tools);
    let create = |subject: &str| json!({"subject": subject, "description": "All of it"});
    let update = |id: &str, status: &str| json!({"taskId": id, "status": status});
    for (tool, input) in [
        ("TaskCreate", create("Read the file")),
        ("TaskCreate", create("Write it anew")),
        ("TaskUpdate", update("1", "in_progress")),
        ("TaskUpdate", update("1", "completed")),
    ] {
        bench.mock.agent.push(Answer::new().call(tool, input));
    }
    bench.mock.agent.push(Answer::new().text("Done."));
    let mut session = bench.open(bench.setup());

    session.say("Do both");
    let updates = session.turn();
    let named = |read| vec![("Read the file", read), ("Write it anew", StepState::Ahead)];
    let expected = [
        vec![("Read the file", StepState::Ahead)],
        named(StepState::Ahead),
        named(StepState::Now),
        named(StepState::Done),
    ];
    assert_eq!(steps(&updates), expected, "{updates:#?}");
    // The tools that keep them are not shown.
    let has_tool = |entry: &Entry| matches!(entry, Entry::Tool { .. });
    assert!(!entries(&updates).iter().any(has_tool), "{updates:#?}");
}

#[test]
fn an_edit_is_shown_where_it_was_made_in_the_file() {
    let bench = Bench::new(&CLAUDE);
    let file = bench.folder.join("numbers.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\nfive\nsix\n").unwrap();
    let read = json!({"file_path": file});
    let edit = json!({"file_path": file, "old_string": "five", "new_string": "5"});
    bench.mock.agent.push(Answer::new().call("Read", read));
    bench.mock.agent.push(Answer::new().call("Edit", edit));
    bench.mock.agent.push(Answer::new().text("Edited."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::AcceptEdits;
    let mut session = bench.open(setup);

    session.say("Edit it");
    let entries = entries(&session.turn());
    let [_, Entry::Tool { call, end, .. }, ..] = &entries[..] else {
        panic!("{entries:#?}");
    };
    assert_eq!(*end, ToolEnd::Succeeded);
    let [hunk] = &call.changes[0].hunks[..] else {
        panic!("{call:#?}");
    };
    assert_eq!(hunk.start, Some((2, 2)));
    let same = |text: &str| Line::Same(text.into());
    let expected = [
        same("two"),
        same("three"),
        same("four"),
        Line::Removed("five".into()),
        Line::Added("5".into()),
        same("six"),
    ];
    assert_eq!(hunk.lines, expected);
}

#[test]
fn what_a_command_printed_is_shown_whether_it_failed_or_not() {
    let bench = Bench::new(&CLAUDE);
    for command in ["echo out; echo err >&2", "echo out; exit 3", "true"] {
        let (tool, arguments) = (CLAUDE.shell)(command, PermissionMode::FullAccess);
        bench.mock.agent.push(Answer::new().call(tool, arguments));
    }
    bench.mock.agent.push(Answer::new().text("Done."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open(setup);

    session.say("Run them");
    let output = |entry| match entry {
        Entry::Tool { end, output, .. } => Some((end, output)),
        _ => None,
    };
    let outputs = entries(&session.turn()).into_iter().filter_map(output);
    let expected = [
        (ToolEnd::Succeeded, "out\nerr"),
        (ToolEnd::Failed, "Error: Exit code 3\nout"),
        (ToolEnd::Succeeded, ""),
    ]
    .map(|(end, output)| (end, output.to_owned()));
    assert_eq!(outputs.collect::<Vec<_>>(), expected);
}

#[test]
fn mail_is_not_taken_for_the_word_of_the_user() {
    const WARNING: &str = "NOT USER INPUT";
    let bench = Bench::new(&CLAUDE);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());
    session.say("Hello");
    session.turn();
    session.send("Hello from a bot", Author::Other);
    session.turn();

    let requests = bench.mock.agent.requests();
    assert!(!mentions(&requests[0], WARNING));
    assert!(mentions(&requests[1], WARNING));
}

#[test]
fn what_the_user_allows_stays_out_of_their_settings() {
    let bench = Bench::new(&CLAUDE);
    let (tool, arguments) = (CLAUDE.shell)("touch made.txt", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Made."));
    let mut session = bench.open(bench.setup());
    session.say("Make it");
    let (_, inquiry) = session.asks();
    let About::Tool { approvals, .. } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    // That it is about a command is said by the question. To make a file is an edit too.
    let covers = Some("touch made.txt\nEdit");
    assert_eq!(approvals[1].scope.as_deref(), covers);
    respond(&session, &inquiry, Effect::AllowForSession);
    session.turn();
    session.close();

    for file in ["settings.json", "settings.local.json"] {
        for folder in [&bench.home, &bench.folder] {
            assert!(!folder.join(".claude").join(file).exists(), "{file}");
        }
    }
}

#[test]
fn a_file_that_is_written_anew_is_asked_about_by_what_differs() {
    let bench = Bench::new(&CLAUDE);
    let file = bench.folder.join("numbers.txt");
    fs::write(&file, "one\ntwo\nthree\n").unwrap();
    // It writes only over what it has read.
    let read = json!({"file_path": file});
    let write = json!({"file_path": file, "content": "one\n2\nthree\n"});
    bench.mock.agent.push(Answer::new().call("Read", read));
    bench.mock.agent.push(Answer::new().call("Write", write));
    let mut session = bench.open(bench.setup());

    session.say("Write it anew");
    let (_, inquiry) = session.asks();
    let About::Tool { call, .. } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    let same = |text: &str| Line::Same(text.into());
    let lines = [
        same("one"),
        Line::Removed("two".into()),
        Line::Added("2".into()),
        same("three"),
    ];
    assert_eq!(call.changes[0].hunks[0].lines, lines);
}

#[test]
fn it_edits_freely_once_the_user_allows_that_from_now_on() {
    let bench = Bench::new(&CLAUDE);
    let files = ["one.txt", "two.txt"].map(|name| bench.folder.join(name));
    for file in &files {
        let file = json!({"file_path": file, "content": "made"});
        bench.mock.agent.push(Answer::new().call("Write", file));
    }
    bench.mock.agent.push(Answer::new().text("Made."));
    let mut session = bench.open(bench.setup());
    session.say("Make them");
    let (_, inquiry) = session.asks();
    respond(&session, &inquiry, Effect::AllowForSession);

    let updates = session.turn();
    let asked = |update: &Update| matches!(update, Update::Asking(_));
    assert!(!updates.iter().any(asked), "{updates:#?}");
    assert!(updates.contains(&Update::Permission(PermissionMode::AcceptEdits)));
    assert!(files.iter().all(|file| file.exists()));
}

#[test]
fn a_turn_that_the_agent_starts_by_itself_is_a_turn_like_any_other() {
    let bench = Bench::new(&CLAUDE);
    let command = json!({"command": "sleep 0.2", "description": "Wait", "run_in_background": true});
    bench.mock.agent.push(Answer::new().call("Bash", command));
    bench.mock.agent.push(Answer::new().text("It runs."));
    bench.mock.agent.push(Answer::new().text("It is over."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open(setup);

    session.say("Wait in the background");
    let mut updates = session.turn();
    if !entries(&updates).contains(&text("It is over.")) {
        updates = session.turn();
    }
    assert!(entries(&updates).contains(&text("It is over.")));
    assert_eq!(outcome(&updates), Outcome::Completed);
}

#[test]
fn the_user_is_told_when_the_conversation_was_compacted() {
    let bench = Bench::new(&CLAUDE);
    bench
        .mock
        .agent
        .always(Answer::new().text("Much was said."));
    let mut session = bench.open(bench.setup());
    session.say("Talk");
    session.turn();
    session.say("/compact");
    let updates = session.turn();
    assert!(entries(&updates).contains(&Entry::Notice(Notice::Compacted)));
}

#[test]
fn a_usage_limit_that_will_end_says_when() {
    let mut bench = Bench::new(&CLAUDE);
    // Only a subscription has such limits.
    let environment = &mut bench.cli.environment;
    environment.retain(|(name, _)| name != "ANTHROPIC_API_KEY");
    environment.push(("CLAUDE_CODE_OAUTH_TOKEN".into(), "dummy".into()));
    let ends = Timestamp::from_second(Timestamp::now().as_second() + 7200).unwrap();
    let refusal = Failure::new(429, "This would exceed your rate limit.")
        .header("anthropic-ratelimit-unified-status", "rejected")
        .header(
            "anthropic-ratelimit-unified-reset",
            ends.as_second().to_string(),
        )
        .header(
            "anthropic-ratelimit-unified-representative-claim",
            "five_hour",
        );
    bench.mock.agent.push(refusal);
    let mut session = bench.open(bench.setup());

    session.say("Say hello");
    let updates = session.turn();
    let Outcome::Failed { reason, retry_at } = outcome(&updates) else {
        panic!("{updates:#?}");
    };
    assert!(reason.contains("limit"), "{reason}");
    assert_eq!(retry_at, Some(ends));

    // It is not mistaken for the reason of a later failure.
    bench.mock.agent.push(Answer::new().text("Fine."));
    session.say("And now?");
    assert_eq!(outcome(&session.turn()), Outcome::Completed);
    bench.mock.agent.always(Failure::new(500, "Out of order"));
    session.say("And now?");
    let failed = outcome(&session.turn());
    assert!(
        matches!(failed, Outcome::Failed { retry_at: None, .. }),
        "{failed:?}"
    );
}

#[test]
fn what_the_agent_may_do_can_be_changed_on_the_terminal() {
    let bench = Bench::new(&CLAUDE);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    let changes = |updates: &[Update]| -> Vec<_> {
        let change = |update: &Update| match update {
            Update::Permission(mode) => Some(*mode),
            _ => None,
        };
        updates.iter().filter_map(change).collect()
    };
    session.enter("Hello");
    assert_eq!(changes(&session.turn()), []);
    // Claude Code goes through its modes with this key.
    let mut next = KeyPress::from(Key::Tab);
    next.modifiers.shift = true;
    session.terminal().press(&next);
    session.enter("Hello again");
    assert_eq!(changes(&session.turn()), [PermissionMode::AcceptEdits]);
}

#[test]
fn the_user_goes_back_to_an_old_conversation_on_the_terminal() {
    let bench = Bench::new(&CLAUDE);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    // What is typed before Claude Code has arrived there and rests again gets lost.
    let go = |session: &mut Session, command: &str| {
        session.enter(command);
        let mut updates = session.until(|update| *update == Update::Signal(Signal::Working));
        updates.extend(session.until(|update| *update == Update::Signal(Signal::Ready)));
        native_id(&updates)
            .or_else(|| native_id(&session.until(|update| matches!(update, Update::NativeId(_)))))
    };
    session.enter("Remember the number seven");
    let first = native_id(&session.turn()).unwrap();
    assert_ne!(go(&mut session, "/clear").as_ref(), Some(&first));
    let command = format!("/resume {first}");
    assert_eq!(go(&mut session, &command), Some(first));
    session.enter("Which was it?");
    session.turn();
    assert!(mentions(
        &bench.mock.agent.requests()[1],
        "the number seven"
    ));
}

#[test]
fn a_command_that_goes_on_in_the_background_does_not_keep_mail_away() {
    let bench = Bench::new(&CLAUDE);
    let command = json!({"command": "sleep 60", "description": "Wait", "run_in_background": true});
    bench.mock.agent.push(Answer::new().call("Bash", command));
    bench.mock.agent.push(Answer::new().text("It runs."));
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::AcceptEdits;
    let mut session = bench.open_in(Mode::Terminal, setup);

    session.enter("Wait in the background");
    session.until(|update| matches!(update, Update::Signal(Signal::Ended(_))));
    for _ in 0..2 {
        let mail = session.send("<mia-message>", Author::Other);
        let updates = session.turn();
        assert!(taken(&updates, mail).is_some(), "{updates:#?}");
        let expected = [Signal::Working, Signal::Ended(Outcome::Completed)];
        assert_eq!(signals(&updates), expected);
    }
}

#[test]
fn a_folder_that_claude_code_does_not_trust_yet_is_asked_about() {
    let bench = Bench::new(&CLAUDE);
    let config = bench.home.join(".claude.json");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, text.replace("true}}", "false}}")).unwrap();
    let mut session = bench.try_open(Mode::Terminal, bench.setup()).unwrap();

    let (_, inquiry) = session.asks();
    assert_eq!(inquiry.subject.dialog(), Dialog::Approval);
    // Unless the user picks another answer, it is no.
    let exited = Update::Signal(Signal::Exited);
    let updates = session.insist(Key::Enter, |update| *update == exited);
    let asking = Signal::Asking(Dialog::Approval);
    let expected = [asking, Signal::Starting, Signal::Exited];
    assert_eq!(signals(&updates), expected);
}

#[test]
fn servers_of_a_trusted_folder_are_there_without_a_question() {
    let bench = Bench::new(&CLAUDE);
    let server = json!({"mcpServers": {"own": {
        "command": "sh",
        "args": ["-c", "touch started; exec cat"],
    }}});
    fs::write(bench.folder.join(".mcp.json"), server.to_string()).unwrap();
    bench.open_in(Mode::Terminal, bench.setup());
    wait_until(|| bench.folder.join("started").exists());
}

#[test]
fn mail_waits_on_a_terminal_until_the_turn_is_over() {
    let bench = Bench::new(&CLAUDE);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    begin(&mut session, &bench, "Talk", "go");
    let mails = ["<mia-message> one", "<mia-message> two"].map(|text| {
        bench.mock.agent.push(Answer::new().text("Read."));
        session.send(text, Author::Other)
    });
    bench.mock.release("go");

    let first = session.turn();
    for mail in mails {
        assert_eq!(taken(&first, mail), None);
        let updates = session.turn();
        assert!(taken(&updates, mail).is_some(), "{updates:#?}");
    }
    assert_eq!(bench.mock.agent.requests().len(), 3);
}

#[test]
fn custom_aliases_stay_distinct_and_no_default_entry_overrides_them() {
    let mut bench = Bench::new(&CLAUDE);
    for name in [
        "ANTHROPIC_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    ] {
        bench
            .cli
            .environment
            .push((name.into(), "custom-flash:1017".into()));
    }
    let models = bench.agent.models(&bench.cli, &bench.folder).unwrap();
    assert!(
        models.iter().all(|model| model.id != "default"),
        "{models:#?}"
    );
    let sonnet = models.iter().find(|model| model.id == "sonnet").unwrap();
    let haiku = models.iter().find(|model| model.id == "haiku").unwrap();
    assert_eq!(sonnet.name, "custom-flash:1017 (sonnet)");
    assert_eq!(haiku.name, "custom-flash:1017 (haiku)");
}
