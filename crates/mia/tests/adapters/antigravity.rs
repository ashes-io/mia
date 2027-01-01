//! Antigravity CLI.

use std::fs;

use mia_agents::Author;
use mia_domain::{
    Effect, Entry, Line, Mode, OptionValue, Outcome, Passage, PermissionMode, Response, Selection,
    Signal, ToolEnd, Update, Usage,
};
use mia_terminal::Key;
use mock_api::{Answer, Message};
use serde_json::json;

use crate::{
    bench::*,
    on_terminal::native_id,
    scenarios::{goes_no_further, respond},
};

pub(crate) const ANTIGRAVITY: Subject = Subject {
    agent: "antigravity",
    prepare: |url, home| {
        let folder = home.join(".gemini/antigravity-cli");
        fs::create_dir_all(&folder).unwrap();
        let settings = json!({"modelProvider": "gemini"});
        fs::write(folder.join("settings.json"), settings.to_string()).unwrap();
        [
            ("GEMINI_API_KEY", "dummy"),
            ("GOOGLE_GEMINI_BASE_URL", url),
            ("AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
            ("AGY_CLI_MODEL_API_MAX_RETRIES", "1"),
        ]
        .map(|(name, value)| (name.into(), value.into()))
        .into()
    },
    shell: |command, _| {
        (
            "run_command",
            json!({"CommandLine": command, "WaitMsBeforeAsync": 5000, "toolSummary": "Do it"}),
        )
    },
    read: |file| ("read_file", json!({"Path": file})),
    write: |file, content| ("write_file", json!({"Path": file, "Content": content})),
    question: Some(|question, answers| {
        let question = json!({"question": question, "options": answers, "is_multi_select": false});
        ("ask_question", json!({"questions": [question]}))
    }),
    tool_of_mia: |name, arguments| {
        (
            "call_mcp_tool".into(),
            json!({"ServerName": "mia", "ToolName": name, "Arguments": arguments}),
        )
    },
    tells_of_retries: false,
    selections: [
        || selection("gemini-4-neon", "low"),
        || selection("gemini-4-carbon", "medium"),
    ],
    options: |request| {
        let level = &request.options["generationConfig"]["thinkingConfig"]["thinkingLevel"];
        json!(level.as_str().map(str::to_lowercase))
    },
    command: None,
    skill: (".agents/skills/release/SKILL.md", "release"),
    hears_of_commands: Hears::Never,
    terminal: Some(OwnInterface {
        set_up: |home, _| {
            let cache = home.join(".gemini/antigravity-cli/cache");
            fs::create_dir_all(&cache).unwrap();
            let done = json!({
                "consumerOnboardingComplete": true,
                "enterpriseOnboardingComplete": false,
                "onboardingComplete": true,
            });
            fs::write(cache.join("onboarding.json"), done.to_string()).unwrap();
        },
        accept: Key::Enter,
        begin_again: "/clear",
        leave: "/exit",
    }),
};

fn selection(model: &str, thinking: &str) -> Selection {
    Selection {
        model: Some(model.into()),
        options: [("thought_level".into(), OptionValue::Text(thinking.into()))].into(),
    }
}

crate::every_scenario!(ANTIGRAVITY);
crate::every_scenario_on_a_terminal!(ANTIGRAVITY);

#[test]
fn what_antigravity_does_not_know_behind_a_slash_stays_away_from_its_model() {
    goes_no_further(&ANTIGRAVITY, "release");
}

#[test]
fn mail_that_comes_during_a_turn_is_read_in_it_and_not_as_the_users_words() {
    let bench = Bench::new(&ANTIGRAVITY);
    let (tool, arguments) = (ANTIGRAVITY.shell)("touch made.txt", PermissionMode::Ask);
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
    assert!(mail.contains("not actually sent by the user"), "{mail}");
    let words = told("And look at the tests");
    assert!(words.contains("<USER_REQUEST>"), "{words}");
}

/// An agent that will start a command and wait until there is a file named `go`. It has something
/// to say when the command runs, when it is asked meanwhile, and when the command is over.
fn waiting_agent(mode: Mode) -> (Bench, Session) {
    let bench = Bench::new(&ANTIGRAVITY);
    let command = "while [ ! -e go ]; do sleep 0.1; done";
    let arguments =
        json!({"CommandLine": command, "WaitMsBeforeAsync": 100, "toolSummary": "Wait"});
    let call = Answer::new().call("run_command", arguments);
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
fn a_question_is_answered_in_the_users_own_words() {
    let bench = Bench::new(&ANTIGRAVITY);
    let questions = json!([
        {"question": "Which colour?", "options": ["Red", "Blue"], "is_multi_select": false},
        {"question": "Which sizes?", "options": ["S", "M", "L"], "is_multi_select": true},
    ]);
    let ask = Answer::new().call("ask_question", json!({"questions": questions}));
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
    for words in ["A1: Green", "A2: S, L"] {
        assert!(result.contains(words), "{result}");
    }
}

#[test]
fn an_edit_is_shown_where_it_was_made_in_the_file() {
    let bench = Bench::new(&ANTIGRAVITY);
    let file = bench.folder.join("numbers.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\nfive\nsix\n").unwrap();
    let edit = json!({"Path": file, "Target": "five", "Replacement": "5"});
    bench.mock.agent.push(Answer::new().call("edit_file", edit));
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
    let bench = Bench::new(&ANTIGRAVITY);
    let (tool, arguments) = (ANTIGRAVITY.shell)("echo out; exit 3", PermissionMode::FullAccess);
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
    assert!(output.contains("code 3"), "{output}");
    assert!(output.ends_with("out"), "{output}");
}

#[test]
fn nothing_of_the_users_own_is_changed() {
    let bench = Bench::new(&ANTIGRAVITY);
    let own = bench.home.join(".gemini/antigravity-cli");
    let settings = || fs::read_to_string(own.join("settings.json")).unwrap();
    let before = settings();
    bench.agent.models(&bench.cli, &bench.private()).unwrap();
    // Looking at the models begins no conversation that the user would find among theirs.
    let conversations = fs::read_dir(own.join("conversations"));
    assert_eq!(conversations.map_or(0, Iterator::count), 0);

    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut setup = bench.setup();
    setup.settings.selection = (ANTIGRAVITY.selections[1])();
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
