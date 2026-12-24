//! What every agent has to do in the same way while the user works in its own interface.

use mia_agents::{Author, OpenError, Settings};
use mia_bridge::{Call, ToolResult};
use mia_domain::{
    Dialog, Entry, Mode, Outcome, PermissionMode, Response, Signal, Subject as About, Update,
};
use mia_terminal::Key;
use mock_api::{Answer, Failure};
use serde_json::json;
use uuid::Uuid;

use crate::{bench::*, scenarios::a_picture_is_seen_in};

/// Has every scenario run as a test of its own.
#[macro_export]
macro_rules! every_scenario_on_a_terminal {
    ($subject:expr) => {
        $crate::every_scenario! { $subject, on_terminal =>
            a_turn_the_user_starts_is_followed
            an_approval_is_given_on_the_terminal
            full_access_is_asked_about_neither_at_the_start_nor_later
            a_question_is_answered_on_the_terminal
            what_the_user_stops_was_interrupted
            what_the_user_stops_at_once_was_interrupted
            mia_can_stop_a_turn
            mail_leaves_a_draft_alone
            mail_that_comes_during_a_turn_is_read
            mail_does_not_follow_a_turn_the_user_stops
            words_of_the_user_from_elsewhere_leave_a_draft_alone
            a_picture_of_the_user_from_elsewhere_is_seen
            the_user_begins_another_conversation
            a_conversation_changes_its_mode_and_goes_on
            a_conversation_that_does_not_exist_does_not_open
            the_settings_count_from_the_start
            new_settings_count_without_a_new_start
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

/// Mail reaches the agent while the user has something half-typed.
fn keeps_drafts(bench: &Bench) -> bool {
    bench.abilities(Mode::Terminal).keeps_drafts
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
pub fn begin(session: &mut Session, bench: &Bench, text: &str, held: &str) {
    let before = bench.mock.agent.requests().len();
    let answer = Answer::new().text("Half a sen").hold(held).text("tence.");
    bench.mock.agent.push(answer);
    session.enter(text);
    session.until(is_working);
    bench.mock.agent.wait_for(before + 1);
}

/// The user stops the turn. The agent's own interface can learn a moment later than mia that there
/// is one.
#[track_caller]
fn stop(session: &mut Session) -> Vec<Update> {
    let stopped = Update::Signal(Signal::Ended(Outcome::Interrupted));
    session.insist(Key::Escape, |update| *update == stopped)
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
    // The agent shows it all itself, except what the turn has used.
    let is_shown = |entry: &Entry| !matches!(entry, Entry::Ended { usage: Some(_), .. });
    assert!(!entries(&updates).iter().any(is_shown), "{updates:#?}");
    assert!(mentions(&bench.mock.agent.requests()[0], "Say hello"));
}

pub fn a_picture_of_the_user_from_elsewhere_is_seen(subject: &Subject) {
    a_picture_is_seen_in(subject, Mode::Terminal);
}

pub fn an_approval_is_given_on_the_terminal(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("touch made.txt", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Made."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Make it");
    let (_, inquiry) = session.asks();
    assert_eq!(inquiry.subject.dialog(), Dialog::Approval);
    if let About::Elsewhere { words, .. } = &inquiry.subject {
        assert!(words.is_some());
        // Only there can it be answered.
        let answer = Response::Approval("allow".into());
        session.agent().answer(&inquiry.id, answer);
    }
    session.until(|update| matches!(update, Update::Signal(Signal::Asking(_))));
    assert!(!bench.folder.join("made.txt").exists());
    let answered = Update::Withdrawn(inquiry.id);
    session.insist(own(subject).accept, |update| *update == answered);
    let updates = session.turn();

    let expected = [Signal::Working, Signal::Ended(Outcome::Completed)];
    assert_eq!(signals(&updates), expected);
    assert!(bench.folder.join("made.txt").exists());
}

/// The user has given it in mia, and never before in the agent's own interface.
pub fn full_access_is_asked_about_neither_at_the_start_nor_later(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("touch made.txt", PermissionMode::FullAccess);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Made."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open_in(Mode::Terminal, setup);

    session.enter("Make it");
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
    stop(&mut session);
}

pub fn what_the_user_stops_at_once_was_interrupted(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().hold("never"));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Talk");
    session.until(is_working);
    stop(&mut session);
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
    let text = "<mia-message from=\"Bob & Co\">\nOne\nTwo</mia-message>";
    let mail = session.send(text, Author::Other);
    let is_read = |session: &mut Session| {
        let updates = session.turn();
        assert!(taken(&updates, mail).is_some(), "{updates:#?}");
        assert_eq!(ended(&updates), Outcome::Completed);
    };
    if keeps_drafts(&bench) {
        is_read(&mut session);
        assert!(!mentions(&bench.mock.agent.requests()[0], "half a"));
    }
    session.enter("thought");
    assert_eq!(taken(&session.turn(), mail), None);
    if !keeps_drafts(&bench) {
        is_read(&mut session);
    }

    let requests = bench.mock.agent.requests();
    assert_eq!(requests.len(), 2);
    for words in [text, "half a thought"] {
        assert!(mentions(&requests[1], words), "{words}");
    }
}

pub fn mail_that_comes_during_a_turn_is_read(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    begin(&mut session, &bench, "Talk", "go");
    bench.mock.agent.always(Answer::new().text("Read."));
    let mails = ["<mia-message> one", "<mia-message> two"]
        .map(|text| (text, session.send(text, Author::Other)));
    bench.mock.release("go");

    let mut updates = Vec::new();
    for (_, mail) in mails {
        while taken(&updates, mail).is_none() {
            updates.extend(session.turn());
        }
    }
    let is_over = |signal: &Signal| matches!(signal, Signal::Ended(_));
    let done = Signal::Ended(Outcome::Completed);
    let mut ends = signals(&updates).into_iter().filter(is_over);
    assert!(ends.all(|end| end == done), "{updates:#?}");
    let requests = bench.mock.agent.requests();
    for (text, _) in mails {
        assert!(mentions(requests.last().unwrap(), text), "{text}");
    }
}

pub fn mail_does_not_follow_a_turn_the_user_stops(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    begin(&mut session, &bench, "Talk", "never");
    let mail = session.send("<mia-message> one", Author::Other);
    let mut updates = stop(&mut session);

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

pub fn words_of_the_user_from_elsewhere_leave_a_draft_alone(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    let first = session.say("Hello\nfrom the inbox");
    let updates = session.turn();
    assert!(taken(&updates, first).is_some(), "{updates:#?}");

    session.terminal().paste("half a ");
    let second = session.say("Merge it");
    // What need not go through the keyboard need not wait for the draft.
    let mail = session.send("<mia-message>", Author::Other);
    let mut updates = Vec::new();
    while keeps_drafts(&bench) && taken(&updates, mail).is_none() {
        updates.extend(session.turn());
    }
    session.enter("thought");
    let is_sent = |words| {
        let requests = bench.mock.agent.requests();
        requests.iter().any(|request| mentions(request, words))
    };
    let is_waiting = |updates: &[Update]| {
        let mut sent = [second, mail].into_iter();
        sent.any(|id| taken(updates, id).is_none()) || !is_sent("half a thought")
    };
    while is_waiting(&updates) {
        updates.extend(session.turn());
    }
    for words in ["Hello\nfrom the inbox", "<mia-message>", "Merge it"] {
        assert!(is_sent(words), "{words}");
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
    let mut later = if keeps_drafts(&bench) {
        let mail = session.send("<mia-message>", Author::Other);
        let later = session.turn();
        assert!(taken(&later, mail).is_some(), "{later:#?}");
        later
    } else {
        // The box may not be empty before the user has sent something. The agent does not say when
        // the other conversation is there, so they may be too fast at first.
        let greet = |_| {
            session.enter("Hello");
            Some(session.turn()).filter(|updates| native_id(updates).is_some())
        };
        (0..10).find_map(greet).expect("there is another one")
    };
    later.splice(..0, updates);
    let second = native_id(&later);
    assert!(second.is_some() && second != first, "{first:?} {second:?}");
    let requests = bench.mock.agent.requests();
    assert!(!mentions(requests.last().unwrap(), "seven"));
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
    let (tool, arguments) = (subject.write)(&bench.folder.join("made.txt"), "one\n");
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

/// Only of agents that say so.
pub fn new_settings_count_without_a_new_start(subject: &Subject) {
    let bench = Bench::new(subject);
    if !bench.agent.profile().terminal.unwrap().takes_settings {
        return;
    }
    for answer in ["The first.", "The second.", "The third."] {
        bench.mock.agent.push(Answer::new().text(answer));
    }
    let [first, second] = subject.selections.map(|selection| Settings {
        selection: selection(),
        ..Settings::default()
    });
    let mut setup = bench.setup();
    setup.settings = first.clone();
    let mut session = bench.open_in(Mode::Terminal, setup);
    session.enter("One");
    session.turn();
    session.agent().change(second.clone());
    session.send("Two", Author::User);
    session.turn();
    // The agent's own interface may take a moment to hear of it, but this comes later.
    session.sees("The second.");
    session.enter("Three");
    session.turn();

    let requests = bench.mock.agent.requests();
    let asked: Vec<_> = requests.iter().map(subject.options).collect();
    let chosen = [&first, &second, &second];
    let chosen = chosen.map(|it| json!(it.selection.options.values().next().unwrap()));
    assert_eq!(asked, chosen);
}

pub fn a_server_that_fails_ends_only_the_turn(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Failure::new(503, "Out of order"));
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
    let arguments = json!({"title": "Fix it", "done_means": "Tests pass"});
    let (tool, arguments) = (subject.tool_of_mia)("create_item", arguments);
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
