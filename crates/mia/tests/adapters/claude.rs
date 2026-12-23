//! Claude Code.

use std::fs;

use mia_agents::Author;
use mia_domain::{
    Effect, Entry, Line, Notice, OptionValue, Outcome, PermissionMode, Selection, ToolEnd,
};
use mock_api::Answer;
use serde_json::json;

use crate::{bench::*, scenarios::respond};

const CLAUDE: Subject = Subject {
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
    write: |file, content| ("Write", json!({"file_path": file, "content": content})),
    question: Some(|question, answers| {
        let options: Vec<_> = answers
            .iter()
            .map(|answer| json!({"label": answer, "description": format!("Take {answer}")}))
            .collect();
        let question = json!({"question": question, "header": "Pick", "options": options, "multiSelect": false});
        ("AskUserQuestion", json!({"questions": [question]}))
    }),
    tool_of_mia: |name| format!("mcp__mia__{name}"),
    selections: [|| selection("sonnet", "low"), || selection("opus", "max")],
    options: |request| request.options["output_config"]["effort"].clone(),
};

fn selection(model: &str, effort: &str) -> Selection {
    Selection {
        model: Some(model.into()),
        options: [("effortLevel".into(), OptionValue::Text(effort.into()))].into(),
    }
}

crate::every_scenario!(CLAUDE);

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
