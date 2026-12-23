//! What every agent has to do in the same way while the user works in its own interface.

use mia_agents::{Author, OpenError};
use mia_bridge::{Call, ToolResult};
use mia_domain::{
    Dialog, Mode, Outcome, PermissionMode, Response, Signal, Subject as About, Update,
};
use mia_terminal::Key;
use mock_api::{Answer, Failure};
use serde_json::json;
use uuid::Uuid;

use crate::bench::*;

/// Has every scenario run as a test of its own.
#[macro_export]
macro_rules! every_scenario_on_a_terminal {
    ($subject:expr) => {
        $crate::every_scenario! { $subject, on_terminal =>
            a_turn_the_user_starts_is_followed
            an_approval_is_given_on_the_terminal
            a_question_is_answered_on_the_terminal
            what_the_user_stops_was_interrupted
            what_the_user_stops_at_once_was_interrupted
            mia_can_stop_a_turn
            mail_leaves_a_draft_alone
            mail_waits_until_the_turn_is_over
            mail_does_not_follow_a_turn_the_user_stops
            words_of_the_user_from_elsewhere_are_typed_once_the_draft_is_sent
            the_user_begins_another_conversation
            a_conversation_changes_its_mode_and_goes_on
            a_conversation_that_does_not_exist_does_not_open
            the_settings_count_from_the_start
            a_server_that_fails_ends_only_the_turn
            the_user_leaves
            a_killed_program_has_exited
            the_tools_of_mia_are_there_at_once
        }
    };
}

fn own(subject: &Subject) -> &OwnInterface {
    subject.terminal.as_ref().expect("the agent has a terminal")
}

/// How the last turn ended.
#[track_caller]
fn ended(updates: &[Update]) -> Outcome {
    match signals(updates).pop() {
        Some(Signal::Ended(outcome)) => outcome,
        _ => panic!("the turn is not over: {updates:#?}"),
    }
}

pub fn native_id(updates: &[Update]) -> Option<String> {
    let id = |update: &Update| match update {
        Update::NativeId(id) => Some(id.clone()),
        _ => None,
    };
    updates.iter().rev().find_map(id)
}

fn is_working(update: &Update) -> bool {
    *update == Update::Signal(Signal::Working)
}

/// Asks the agent something and waits until it has begun to answer.
fn begin(session: &mut Session, bench: &Bench, text: &str, held: &str) {
    let before = bench.mock.agent.requests().len();
    let answer = Answer::new().text("Half a sen").hold(held).text("tence.");
    bench.mock.agent.push(answer);
    session.enter(text);
    session.until(is_working);
    bench.mock.agent.wait_for(before + 1);
}

pub fn a_turn_the_user_starts_is_followed(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.push(Answer::new().text("Hello."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Say hello");
    let updates = session.turn();

    let expected = [Signal::Working, Signal::Ended(Outcome::Completed)];
    assert_eq!(signals(&updates), expected);
    assert!(native_id(&updates).is_some(), "{updates:#?}");
    // The agent shows it all itself.
    assert_eq!(entries(&updates), []);
    assert!(mentions(&bench.mock.agent.requests()[0], "Say hello"));
}

pub fn an_approval_is_given_on_the_terminal(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("touch made.txt", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Made."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Make it");
    let (_, inquiry) = session.asks();
    let About::Elsewhere { dialog, words } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    assert_eq!(*dialog, Dialog::Approval);
    assert!(words.is_some());
    // Only there can it be answered.
    let answer = Response::Approval("allow".into());
    session.agent().answer(&inquiry.id, answer);
    session.until(|update| matches!(update, Update::Signal(Signal::Asking(_))));
    assert!(!bench.folder.join("made.txt").exists());
    let answered = Update::Withdrawn(inquiry.id);
    session.insist(own(subject).accept, |update| *update == answered);
    let updates = session.turn();

    let expected = [Signal::Working, Signal::Ended(Outcome::Completed)];
    assert_eq!(signals(&updates), expected);
    assert!(bench.folder.join("made.txt").exists());
}

pub fn a_question_is_answered_on_the_terminal(subject: &Subject) {
    let Some(question) = subject.question else {
        return;
    };
    let bench = Bench::new(subject);
    let (tool, arguments) = question("Which colour?", &["Red", "Blue"]);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Red it is."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Ask me");
    let (_, inquiry) = session.asks();
    assert_eq!(inquiry.subject.dialog(), Dialog::Question);
    session.insist(own(subject).accept, is_working);
    assert_eq!(ended(&session.turn()), Outcome::Completed);
    assert!(mentions(&bench.mock.agent.requests()[1], "Red"));
}

pub fn what_the_user_stops_was_interrupted(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    begin(&mut session, &bench, "Talk", "never");
    session.press(Key::Escape);
    assert_eq!(ended(&session.turn()), Outcome::Interrupted);
}

pub fn what_the_user_stops_at_once_was_interrupted(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().hold("never"));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Talk");
    session.until(is_working);
    let stopped = Update::Signal(Signal::Ended(Outcome::Interrupted));
    session.insist(Key::Escape, |update| *update == stopped);
}

pub fn mia_can_stop_a_turn(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    // Nothing goes on yet, so there is nothing to stop.
    session.agent().interrupt();
    begin(&mut session, &bench, "Talk", "never");
    let waiting = session.send("Later", Author::Other);
    session.agent().interrupt();
    let mut updates = session.turn();
    assert_eq!(ended(&updates), Outcome::Interrupted);

    bench.mock.agent.push(Answer::new().text("Here I am."));
    let next = session.send("Go on", Author::Other);
    updates.extend(session.turn());
    assert_eq!(ended(&updates), Outcome::Completed);
    assert!(taken(&updates, next).is_some());
    assert_eq!(taken(&updates, waiting), None);
}

pub fn mail_leaves_a_draft_alone(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.terminal().paste("half a ");
    let mail = session.send(
        "<mia-message from=\"Bob & Co\">\nOne\nTwo</mia-message>",
        Author::Other,
    );
    let updates = session.turn();
    assert!(taken(&updates, mail).is_some(), "{updates:#?}");
    assert_eq!(ended(&updates), Outcome::Completed);
    session.enter("thought");
    session.turn();

    let requests = bench.mock.agent.requests();
    assert!(mentions(
        &requests[0],
        "<mia-message from=\"Bob & Co\">\nOne\nTwo</mia-message>"
    ));
    assert!(!mentions(&requests[0], "half a"));
    assert!(mentions(&requests[1], "half a thought"));
}

pub fn mail_waits_until_the_turn_is_over(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    begin(&mut session, &bench, "Talk", "go");
    let mails = ["<mia-message> one", "<mia-message> two"].map(|text| {
        bench.mock.agent.push(Answer::new().text("Read."));
        session.send(text, Author::Other)
    });
    bench.mock.release("go");

    let first = session.turn();
    assert_eq!(ended(&first), Outcome::Completed);
    for mail in mails {
        assert_eq!(taken(&first, mail), None);
        let updates = session.turn();
        assert!(taken(&updates, mail).is_some(), "{updates:#?}");
        assert_eq!(ended(&updates), Outcome::Completed);
    }
    assert_eq!(bench.mock.agent.requests().len(), 3);
}

pub fn mail_does_not_follow_a_turn_the_user_stops(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    begin(&mut session, &bench, "Talk", "never");
    let mail = session.send("<mia-message> one", Author::Other);
    session.press(Key::Escape);
    let mut updates = session.turn();
    assert_eq!(ended(&updates), Outcome::Interrupted);

    bench.mock.agent.always(Answer::new().text("Here I am."));
    session.enter("Go on");
    updates.extend(session.turn());
    assert_eq!(ended(&updates), Outcome::Completed);
    assert_eq!(taken(&updates, mail), None);
    let requests = bench.mock.agent.requests();
    assert!(
        !requests
            .iter()
            .any(|request| mentions(request, "<mia-message>"))
    );
}

pub fn words_of_the_user_from_elsewhere_are_typed_once_the_draft_is_sent(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    let first = session.say("Hello\nfrom the inbox");
    let updates = session.turn();
    assert!(taken(&updates, first).is_some(), "{updates:#?}");

    session.terminal().paste("half a ");
    let second = session.say("Merge it");
    // What does not go through the keyboard need not wait.
    let mail = session.send("<mia-message>", Author::Other);
    let updates = session.turn();
    assert!(taken(&updates, mail).is_some(), "{updates:#?}");
    assert_eq!(taken(&updates, second), None);
    session.enter("thought");
    let updates = session.turn();
    assert_eq!(taken(&updates, second), None);
    let updates = session.turn();
    assert!(taken(&updates, second).is_some(), "{updates:#?}");

    let requests = bench.mock.agent.requests();
    assert_eq!(requests.len(), 4);
    for (request, words) in requests.iter().zip([
        "Hello\nfrom the inbox",
        "<mia-message>",
        "half a thought",
        "Merge it",
    ]) {
        assert!(mentions(request, words), "{words}: {:#?}", request.messages);
    }
}

pub fn the_user_begins_another_conversation(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Remember the number seven");
    let first = native_id(&session.turn());

    session.enter(own(subject).begin_again);
    let updates = session.until(|update| *update == Update::Signal(Signal::Ready));
    // Nobody has stopped anything, so mail may come.
    let stopped = Signal::Ended(Outcome::Interrupted);
    assert!(!signals(&updates).contains(&stopped), "{updates:#?}");
    let mail = session.send("<mia-message>", Author::Other);
    let mut later = session.turn();
    assert!(taken(&later, mail).is_some(), "{later:#?}");
    later.splice(..0, updates);
    let second = native_id(&later);
    assert!(second.is_some() && second != first, "{first:?} {second:?}");
    let requests = bench.mock.agent.requests();
    assert!(!mentions(&requests[1], "seven"));
}

pub fn a_conversation_changes_its_mode_and_goes_on(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut setup = bench.setup();
    let mut session = bench.open(setup.clone());
    session.say("Remember the number seven");
    setup.resume = native_id(&session.turn());
    assert!(setup.resume.is_some());

    let still_open = |mode| {
        let error = bench.try_open(mode, setup.clone()).err();
        assert!(matches!(error, Some(OpenError::StillOpen)), "{error:?}");
    };
    still_open(Mode::Terminal);
    session.close();
    let mut session = bench.open_in(Mode::Terminal, setup.clone());
    session.enter("And eight");
    let updates = session.turn();
    let same = native_id(&updates).is_none_or(|id| Some(id) == setup.resume);
    assert!(same, "{updates:#?}");

    still_open(Mode::Chat);
    session.close();
    let mut session = bench.open(setup);
    session.say("Which were they?");
    session.turn();

    let requests = bench.mock.agent.requests();
    let last = requests.last().unwrap();
    for words in ["the number seven", "And eight", "Which were they?"] {
        assert!(mentions(last, words), "{words}: {:#?}", last.messages);
    }
}

pub fn a_conversation_that_does_not_exist_does_not_open(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut setup = bench.setup();
    setup.resume = Some(Uuid::new_v4().into());
    match bench.try_open(Mode::Terminal, setup) {
        Err(OpenError::ConversationLost) => {}
        Err(error) => panic!("{error:?}"),
        // The program says so on the terminal, and ends without ever having been ready.
        Ok(mut session) => {
            let updates = session.until(|update| *update == Update::Signal(Signal::Exited));
            assert_eq!(signals(&updates), [Signal::Exited]);
        }
    }
}

pub fn the_settings_count_from_the_start(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("touch made.txt", PermissionMode::AcceptEdits);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Made."));
    let mut setup = bench.setup();
    let selection = (subject.selections[0])();
    let option = json!(selection.options.values().next().unwrap());
    setup.settings.selection = selection;
    setup.settings.permission = PermissionMode::AcceptEdits;
    setup.instructions = "You are the first.".into();
    let mut session = bench.open_in(Mode::Terminal, setup);

    session.enter("Make it");
    let updates = session.turn();

    assert_eq!(ended(&updates), Outcome::Completed);
    let requests = bench.mock.agent.requests();
    assert_eq!((subject.options)(&requests[0]), option);
    assert!(mentions(&requests[0], "You are the first."));
}

pub fn a_server_that_fails_ends_only_the_turn(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Failure::new(500, "Out of order"));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Say hello");
    let Outcome::Failed { reason, .. } = ended(&session.turn()) else {
        panic!("it has not failed");
    };
    assert!(reason.contains("Out of order"), "{reason}");

    bench.mock.agent.push(Answer::new().text("Back again."));
    let mail = session.send("<mia-message>", Author::Other);
    let updates = session.turn();
    assert!(taken(&updates, mail).is_some(), "{updates:#?}");
    assert_eq!(ended(&updates), Outcome::Completed);
}

pub fn the_user_leaves(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Say hello");
    session.turn();
    session.enter(own(subject).leave);
    let updates = session.until(|update| *update == Update::Signal(Signal::Exited));
    let stopped = Signal::Ended(Outcome::Interrupted);
    assert!(!signals(&updates).contains(&stopped), "{updates:#?}");
}

pub fn a_killed_program_has_exited(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    begin(&mut session, &bench, "Talk", "never");
    bench.kill_agent();
    let updates = session.until(|update| *update == Update::Signal(Signal::Exited));
    // The turn has not ended, it was cut off.
    assert_eq!(signals(&updates), [Signal::Exited]);
}

pub fn the_tools_of_mia_are_there_at_once(subject: &Subject) {
    let bench = Bench::new(subject);
    let tool = (subject.tool_of_mia)("create_item");
    let arguments = json!({"title": "Fix it", "done_means": "Tests pass"});
    bench.mock.agent.push(Answer::new().call(&tool, arguments));
    bench.mock.agent.push(Answer::new().text("Tracked."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Track it");
    let (call, responder) = bench.called();
    assert!(matches!(call, Call::CreateItem { .. }), "{call:?}");
    responder.send(ToolResult::ok("It is #12.")).unwrap();
    let updates = session.turn();
    // It was not asked about.
    let expected = [Signal::Working, Signal::Ended(Outcome::Completed)];
    assert_eq!(signals(&updates), expected);
    assert!(mentions(&bench.mock.agent.requests()[1], "It is #12."));
}
