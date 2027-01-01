//! OpenCode.

use std::{fs, thread, time::Duration};

use mia_agents::Author;
use mia_domain::{
    Effect, Entry, Line, Mode, OptionValue, Outcome, Passage, PermissionMode, Response, Selection,
    Signal, ToolEnd, Update, Usage,
};
use mia_terminal::Key;
use mock_api::{Answer, Failure, Message};
use serde_json::{Value, json};

use crate::{
    bench::*,
    on_terminal::native_id,
    scenarios::{self, goes_no_further, offers, respond},
};

pub(crate) const OPENCODE: Subject = Subject {
    agent: "opencode",
    prepare: |url, home| {
        let folder = home.join(".config/opencode");
        let plugins = folder.join("plugins/retry");
        fs::create_dir_all(&plugins).unwrap();
        let config = json!({
            "model": "anthropic/claude-sonnet-4-6",
            "update": "disable",
            "share": "disabled",
            "automations": false,
            "warming": false,
            "lsp": false,
            "formatter": false,
            "provider": {
                "anthropic": {
                    "options": {
                        "apiKey": "dummy",
                        "baseURL": format!("{url}/v1"),
                    },
                },
                "openai": {
                    "options": {
                        "apiKey": "dummy",
                        "baseURL": format!("{url}/v1"),
                    },
                },
            },
        });
        fs::write(folder.join("opencode.json"), config.to_string()).unwrap();
        let retry = r#"export default {
            id: "test.retry",
            setup(ctx) {
                ctx.session.hook("retry", (event) => {
                    event.decision = event.attempt > 2 ? { retry: false } : { retry: true, delay: 10 };
                });
            },
        };"#;
        fs::write(plugins.join("server.js"), retry).unwrap();
        vec![("OPENCODE_DISABLE_MODELS_FETCH".into(), "1".into())]
    },
    shell: |command, _| ("shell", json!({"command": command})),
    read: |file| ("read", json!({"path": file})),
    write: |file, content| ("write", json!({"path": file, "content": content})),
    question: Some(|question, answers| {
        let options: Vec<_> = answers
            .iter()
            .map(|label| json!({"label": label, "description": format!("Take {label}")}))
            .collect();
        let q = json!({"header": "Pick", "question": question, "options": options});
        ("question", json!({"questions": [q]}))
    }),
    tool_of_mia: |name, arguments| (format!("mia_{name}"), arguments),
    tells_of_retries: true,
    selections: [
        || selection("anthropic/claude-opus-4-6", "low"),
        || selection("openai/gpt-5.2", "high"),
    ],
    options: |request| {
        if let Some(reasoning) = request.options.get("reasoning")
            && !reasoning["effort"].is_null()
        {
            return reasoning["effort"].clone();
        }
        if let Some(output) = request.options.get("output_config")
            && let Some(effort) = output["effort"].as_str()
        {
            return json!(effort);
        }
        let budget = request
            .options
            .get("thinking")
            .and_then(|thinking| thinking["budget_tokens"].as_u64());
        match budget {
            Some(..2000) => json!("low"),
            Some(2000..10000) => json!("medium"),
            Some(10000..) => json!("high"),
            None => Value::Null,
        }
    },
    command: Some(".opencode/commands/release.md"),
    skill: (".agents/skills/release/SKILL.md", "release"),
    hears_of_commands: Hears::WithTheNextWords,
    terminal: Some(OwnInterface {
        set_up: |_, _| {},
        accept: Key::Enter,
        begin_again: "/new",
        leave: "/exit",
    }),
};

fn selection(model: &str, effort: &str) -> Selection {
    Selection {
        model: Some(model.into()),
        options: [("effort".into(), OptionValue::Text(effort.into()))].into(),
    }
}

crate::every_scenario!(OPENCODE);
crate::every_scenario_on_a_terminal!(OPENCODE);

#[test]
fn a_file_that_the_user_names_is_read() {
    scenarios::a_file_that_the_user_names_is_read(&OPENCODE);
}

#[test]
fn a_provider_hears_of_mia() {
    for mode in [Mode::Chat, Mode::Terminal] {
        for headers in scenarios::headers_of_a_turn(&Bench::new(&OPENCODE), mode) {
            let agent = &headers["user-agent"];
            assert!(agent.ends_with("/mia"), "{mode:?}: {agent}");
        }
    }
}

#[test]
fn a_subagent_that_the_user_names_is_to_do_it() {
    let bench = Bench::new(&OPENCODE);
    bench.mock.agent.push(Answer::new().text("Found."));
    let mut session = bench.try_open(Mode::Chat, bench.setup()).unwrap();
    session.until(|update| offers(update, "@general"));

    session.say("@general find the tests");
    session.turn();
    let request = &bench.mock.agent.requests()[0];
    assert!(mentions(request, "@general find the tests"), "{request:#?}");
}

#[test]
fn what_only_its_own_interface_has_stays_away_from_the_model() {
    goes_no_further(&OPENCODE, "themes");
}

#[test]
fn compacting_can_fail_and_be_stopped() {
    let bench = Bench::new(&OPENCODE);
    bench.mock.agent.push(Answer::new().text("Much was said."));
    bench.mock.agent.always(Failure::new(400, "Not today"));
    let mut session = bench.open(bench.setup());
    session.say("Talk");
    session.turn();

    session.say("/compact");
    let updates = session.turn();
    let Outcome::Failed { reason, .. } = outcome(&updates) else {
        panic!("{updates:#?}");
    };
    assert!(reason.contains("Not today"), "{reason}");

    bench.mock.agent.always(Answer::new().hold("never"));
    let asked = bench.mock.agent.requests().len();
    session.say("/compact");
    bench.mock.agent.wait_for(asked + 1);
    session.agent().interrupt();
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Interrupted, "{updates:#?}");
}

#[test]
fn a_command_that_cannot_run_ends_the_turn() {
    let bench = Bench::new(&OPENCODE);
    let mut session = bench.open(bench.setup());
    session.until(
        |update| matches!(update, Update::Commands(all) if all.iter().any(|it| it.name == "goal")),
    );

    let id = session.say("/goal clear");
    let updates = session.turn();
    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    let failed = Outcome::Failed {
        reason: "No goal is set.".into(),
        retry_at: None,
    };
    assert_eq!(outcome(&updates), failed);
}

#[test]
fn mail_that_comes_during_a_turn_is_read_in_it_and_not_as_the_users_words() {
    let bench = Bench::new(&OPENCODE);
    let (tool, arguments) = (OPENCODE.shell)("touch made.txt", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Both done."));
    let mut session = bench.open(bench.setup());

    session.say("Run it");
    let (_, inquiry) = session.asks();
    let mail = session.send("<mia-message> one", Author::Other);
    let words = session.say("And look at the tests");
    respond(&session, &inquiry, Effect::AllowOnce);
    let updates = session.turn();

    assert!(taken(&updates, mail).is_some(), "{updates:#?}");
    assert!(taken(&updates, words).is_some(), "{updates:#?}");
    let messages = &bench.mock.agent.requests()[1].messages;
    let told = |words: &str| {
        let told = messages.iter().find_map(|message| match message {
            Message::User(text) | Message::Result(text) if text.contains(words) => Some(text),
            _ => None,
        });
        told.unwrap_or_else(|| panic!("no {words} in {messages:#?}"))
    };
    let mail = told("<mia-message> one");
    assert!(mail.contains("not from the user"), "{mail}");
    let words = told("And look at the tests");
    assert!(!words.contains("not from the user"), "{words}");
}

/// An agent that starts a background command and waits until there is a file named `go`.
fn waiting_agent(mode: Mode) -> (Bench, Session) {
    let bench = Bench::new(&OPENCODE);
    let command = "while [ ! -e go ]; do sleep 0.1; done";
    let call = Answer::new().call("shell", json!({"command": command, "background": true}));
    bench.mock.agent.push(call);
    for text in ["It runs.", "It still runs.", "It is over."] {
        bench.mock.agent.push(Answer::new().text(text));
    }
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let session = bench.open_in(mode, setup);
    (bench, session)
}

#[test]
fn an_agent_that_only_waits_for_a_command_listens() {
    let (bench, mut session) = waiting_agent(Mode::Chat);

    session.say("Run it");
    let says = |words: &str| {
        let words = Update::Writing(Passage::Text(words.into()));
        move |update: &Update| *update == words
    };
    let mut updates = session.until(says("It runs."));
    let question = session.say("And now?");
    updates.extend(session.until(says("It still runs.")));
    fs::write(bench.folder.join("go"), "").unwrap();
    updates.extend(session.turn());

    assert!(taken(&updates, question).is_some(), "{updates:#?}");
    let entries = entries(&updates);
    let [first, second, Entry::Tool { end, .. }, third, ended] = &entries[..] else {
        panic!("{entries:#?}");
    };
    let texts = ["It runs.", "It still runs.", "It is over."].map(text);
    assert_eq!([first, second, third], texts.each_ref());
    assert_eq!(*end, ToolEnd::Succeeded);
    let expected = Entry::Ended {
        outcome: Outcome::Completed,
        usage: Some(Usage {
            input: 400,
            cached: 0,
            output: 100,
        }),
    };
    assert_eq!(*ended, expected);
}

#[test]
fn an_agent_that_only_waits_for_a_command_listens_on_a_terminal() {
    let (bench, mut session) = waiting_agent(Mode::Terminal);
    session.enter("Run it");
    bench.mock.agent.wait_for(2);
    let mail = session.send("<mia-message>", Author::Other);
    let updates = session.until(|update| *update == Update::Taken(mail));
    assert_eq!(signals(&updates), [Signal::Working]);
    bench.mock.agent.wait_for(3);
    fs::write(bench.folder.join("go"), "").unwrap();
    let updates = session.turn();
    assert_eq!(signals(&updates), [Signal::Ended(Outcome::Completed)]);
    let requests = bench.mock.agent.requests();
    assert_eq!(requests.len(), 4);
    assert!(mentions(&requests[2], "<mia-message>"));
}

#[test]
fn an_interrupt_stops_a_background_command_and_the_next_turn_goes_on() {
    let bench = Bench::new(&OPENCODE);
    let command = "while true; do echo >> ticks; sleep 0.05; done";
    let call = Answer::new().call("shell", json!({"command": command, "background": true}));
    bench.mock.agent.push(call);
    bench.mock.agent.push(Answer::new().text("It runs."));
    bench
        .mock
        .agent
        .push(Answer::new().text("Next turn works."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open(setup);
    let ticks = || fs::metadata(bench.folder.join("ticks")).map_or(0, |file| file.len());

    session.say("Run it");
    let says_running = Update::Writing(Passage::Text("It runs.".into()));
    let mut updates = session.until(|update| *update == says_running);
    wait_until(|| ticks() > 0);
    // Let `session.execution.succeeded` settle so the session is waiting on the background shell.
    thread::sleep(Duration::from_millis(100));
    session.agent().interrupt();
    updates.extend(session.turn());

    assert_eq!(
        signals(&updates).last(),
        Some(&Signal::Ended(Outcome::Interrupted))
    );
    let stopped = entries(&updates);
    assert!(
        stopped.iter().any(|entry| matches!(
            entry,
            Entry::Tool {
                end: ToolEnd::Canceled,
                ..
            }
        )),
        "{stopped:#?}"
    );
    wait_until(|| {
        let before = ticks();
        thread::sleep(Duration::from_millis(300));
        ticks() == before
    });

    session.say("Go on");
    let next = session.turn();
    assert_eq!(
        signals(&next),
        [Signal::Working, Signal::Ended(Outcome::Completed)]
    );
    let next_entries = entries(&next);
    assert_eq!(next_entries.first(), Some(&text("Next turn works.")));
}

#[test]
fn a_question_is_answered_in_the_users_own_words() {
    let bench = Bench::new(&OPENCODE);
    let option = |label: &str| json!({"label": label, "description": format!("Take {label}")});
    let questions = json!([
        {"header": "Colour", "question": "Which colour?", "options": [option("Red"), option("Blue")], "multiple": false},
        {"header": "Sizes", "question": "Which sizes?", "options": [option("S"), option("M"), option("L")], "multiple": true},
    ]);
    let ask = Answer::new().call("question", json!({"questions": questions}));
    bench.mock.agent.push(ask);
    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut session = bench.open(bench.setup());

    session.say("Ask me");
    let (_, inquiry) = session.asks();
    let answers = [vec!["Green"], vec!["S", "L"]];
    let answers = answers.map(|answers| answers.into_iter().map(Into::into).collect());
    let response = Response::Answers(answers.into());
    session.agent().answer(&inquiry.id, response);
    session.turn();

    let request = &bench.mock.agent.requests()[1];
    let Some(Message::Result(result)) = request.messages.last() else {
        panic!("{:#?}", request.messages);
    };
    for words in ["\"Which colour?\"=\"Green\"", "\"Which sizes?\"=\"S, L\""] {
        assert!(result.contains(words), "{result}");
    }
}

#[test]
fn an_edit_is_shown_where_it_was_made_in_the_file() {
    let bench = Bench::new(&OPENCODE);
    let file = bench.folder.join("numbers.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\nfive\nsix\n").unwrap();
    let edit = json!({"path": file, "oldString": "five", "newString": "5"});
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
    assert_eq!(call.title, "numbers.txt");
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
fn a_command_that_fails_has_failed() {
    let bench = Bench::new(&OPENCODE);
    let (tool, arguments) = (OPENCODE.shell)("echo out; exit 3", PermissionMode::FullAccess);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench
        .mock
        .agent
        .push(Answer::new().text("It did not work."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open(setup);

    session.say("Run it");
    let entries = entries(&session.turn());
    let [Entry::Tool { end, output, .. }, ..] = &entries[..] else {
        panic!("{entries:#?}");
    };
    assert_eq!(*end, ToolEnd::Failed);
    assert!(output.contains("out"), "{output}");
    assert!(output.contains("Exit code: 3"), "{output}");
}

#[test]
fn nothing_of_the_users_own_is_changed() {
    let bench = Bench::new(&OPENCODE);
    let own = bench.home.join(".config/opencode");
    let settings = || fs::read_to_string(own.join("opencode.json")).unwrap();
    let before = settings();
    bench.agent.models(&bench.cli, &bench.private()).unwrap();

    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut setup = bench.setup();
    setup.settings.selection = (OPENCODE.selections[1])();
    setup.settings.permission = PermissionMode::AcceptEdits;
    setup.instructions = "You are the first.".into();
    let mut session = bench.open(setup.clone());
    session.say("Hello");
    setup.resume = native_id(&session.turn());
    session.close();
    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, setup);
    session.enter("And here?");
    session.turn();
    session.close();
    assert_eq!(settings(), before);
    assert_eq!(fs::read_dir(&bench.folder).unwrap().count(), 0);
}
