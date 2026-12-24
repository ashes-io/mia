//! Sessions of the user's own.

use std::{path::Path, thread, time::Duration};

use mia_domain::*;
use mia_models::Helper;
use mia_terminal::Key;
use mock_api::Answer;
use serde_json::json;
use uuid::Uuid;

use crate::bench::*;

#[test]
fn a_restart_in_the_middle_of_a_turn_costs_that_turn_and_nothing_else() {
    let bench = Bench::new();
    let (project, folder) = bench.project("work");
    let write = json!({"file_path": folder.join("one.txt"), "content": "one\n"});
    bench.mock.agent.push(Answer::new().call("Write", write));
    bench.mock.agent.push(
        Answer::new()
            .text("The first is ")
            .hold("never")
            .text("there."),
    );
    let session = bench.session(project);
    bench.say(session, "Write two files");
    bench.say(session, "Then commit them");
    bench.mock.agent.wait_for(2);
    bench.sees_session(session, |session| session.state == SessionState::Working);

    let bench = bench.restart();
    let interrupted = SessionState::Stopped { interrupted: true };
    let left = bench.sees_session(session, |session| session.state == interrupted);
    let [held] = left.queue.prompts() else {
        panic!("{:#?}", left.queue);
    };
    assert_eq!(
        (&*held.words.text, held.state),
        ("Then commit them", PromptState::Held)
    );

    bench.mock.agent.push(Answer::new().text("Both are there."));
    bench.mock.agent.push(Answer::new().text("Committed."));
    bench.does(SessionCommand::Resume(session));
    bench.sees_session(session, |session| {
        session.queue.is_empty() && session.state == SessionState::Idle(Some(Outcome::Completed))
    });
    let requests = bench.mock.agent.requests();
    let went_on = &requests[2];
    assert!(went_on.mentions("Write two files"), "{went_on:#?}");
    assert!(
        went_on.mentions("ended in the middle of your last turn"),
        "{went_on:#?}"
    );
    let said: Vec<_> = bench
        .transcript(session)
        .into_iter()
        .filter(|entry| matches!(entry, Entry::User(_) | Entry::Passage(_) | Entry::Notice(_)))
        .collect();
    let expected = [
        Entry::User("Write two files".into()),
        text_entry("The first is "),
        Entry::Notice(Notice::Nudged(Nudge::GoOn)),
        text_entry("Both are there."),
        Entry::User("Then commit them".into()),
        text_entry("Committed."),
    ];
    assert_eq!(said, expected);
}

#[test]
fn a_conversation_goes_on_in_the_other_mode_and_back_again() {
    let bench = Bench::new();
    let (project, _) = bench.project("work");
    for answer in ["In Chat.", "On the terminal.", "And back."] {
        bench.mock.agent.push(Answer::new().text(answer));
    }
    let session = bench.session(project);
    for (mode, words) in [
        (Mode::Chat, "First"),
        (Mode::Terminal, "Second"),
        (Mode::Chat, "Third"),
    ] {
        bench.does(SessionCommand::SwitchMode { session, mode });
        bench.say(session, words);
        bench.sees_session(session, |session| !session.queue.is_empty());
        bench.sees_session(session, |session| {
            session.mode == mode
                && session.queue.is_empty()
                && session.state == SessionState::Idle(Some(Outcome::Completed))
        });
    }
    let requests = bench.mock.agent.requests();
    let last = requests.last().unwrap();
    for words in ["First", "In Chat.", "Second", "On the terminal.", "Third"] {
        assert!(last.mentions(words), "{words} is missing in {last:#?}");
    }
}

#[test]
fn a_user_who_says_no_in_the_agents_own_interface_reads_there_why_it_does_not_start() {
    let bench = Bench::new();
    let (project, _) = bench.project("work");
    // Claude Code has not heard yet that the user trusts this one.
    bench.trust(Path::new("/elsewhere"));
    let id = Uuid::new_v4().into();
    bench.does(SessionCommand::Start(NewSession {
        id,
        project,
        agent: agent(CLAUDE),
        mode: Some(Mode::Terminal),
        permission: PermissionMode::Ask,
    }));
    let asking = SessionState::Asking(Dialog::Approval);
    bench.sees_session(id, |session| session.state == asking);
    let page = bench.engine.session(id).next_blocking().unwrap();
    let terminal = page.terminal.unwrap();
    // It misses keys that come faster than any person is.
    while terminal.exit().is_none() {
        terminal.press(&Key::Enter.into());
        thread::sleep(Duration::from_millis(1500));
    }
    bench.sees_session(id, |session| match &session.state {
        SessionState::CannotStart(Obstacle::Crashed(crash)) => {
            crash.words.contains("this folder isn't trusted")
        }
        _ => false,
    });
}

#[test]
fn any_program_runs_on_a_terminal_and_nobody_claims_to_know_what_it_does() {
    let bench = Bench::new();
    let (project, _) = bench.project("work");
    let id = Uuid::new_v4().into();
    bench.does(SessionCommand::Start(NewSession {
        id,
        project,
        agent: agent(OWN),
        mode: None,
        permission: PermissionMode::Ask,
    }));
    bench.sees_session(id, |session| session.state == SessionState::Unknown);
    let page = bench.engine.session(id).next_blocking().unwrap();
    page.terminal.unwrap().press(&Key::Enter.into());
    let left = SessionState::Stopped { interrupted: false };
    bench.sees_session(id, |session| session.state == left);
}

#[test]
fn an_agent_writes_a_commit_message() {
    let bench = Bench::new();
    bench.mock.agent.push(Answer::new().text("Add a parser"));
    let diff = "diff --git a/parser.rs b/parser.rs\n+fn parse() {}".into();
    let draft = bench
        .engine
        .draft(Helper::CommitMessage, diff, "English".into());
    let draft = draft.wait().unwrap();
    assert_eq!((&*draft.text, draft.fallback), ("Add a parser", None));
    let requests = bench.mock.agent.requests();
    assert!(requests[0].mentions("+fn parse() {}"), "{requests:#?}");
}
