//! What every agent has to do in the same way.

use std::{collections::BTreeMap, fs, path::PathBuf, thread, time::Duration};

use image::{Rgb, RgbImage};
use mia_agents::{Author, OpenError, Settings};
use mia_bridge::{Call, ToolResult};
use mia_domain::{
    AgentCommand, ChangeKind, Choice, Dialog, Effect, Entry, Inquiry, Line, Mode, Notice,
    OptionKind, Outcome, Passage, PermissionMode, Prefix, Response, Signal, Subject as About,
    ToolEnd, ToolKind, Update, Usage,
};
use mock_api::{Answer, Failure, Message};
use serde_json::json;
use uuid::Uuid;

use crate::bench::*;

/// Has every scenario run as a test of its own.
#[macro_export]
macro_rules! every_scenario {
    ($subject:expr) => {
        $crate::every_scenario! { $subject, scenarios =>
            an_answer_is_streamed_and_then_recorded
            a_file_the_agent_writes_is_shown_as_a_change
            a_picture_is_seen
            a_command_is_offered_and_run
            a_skill_is_offered_and_run
            a_skill_of_the_project_is_offered_to_a_bot_with_a_folder_of_its_own
            the_conversation_is_compacted_when_the_user_wants_it
            what_the_user_writes_for_the_shell_is_run
            a_command_of_the_user_can_be_stopped
            the_project_is_read_without_asking_and_changed_only_after_it
            an_allowed_tool_runs
            a_denied_tool_does_not_run
            what_is_allowed_for_the_session_is_not_asked_again
            a_question_is_answered
            full_access_asks_nothing
            what_the_user_says_during_a_turn_is_read_in_it
            mail_wakes_an_idle_agent_and_waits_for_a_working_one
            an_interrupt_ends_the_turn_and_drops_what_waits
            an_interrupt_withdraws_an_open_inquiry
            an_interrupt_stops_a_running_command
            a_conversation_goes_on_in_another_program
            a_conversation_that_does_not_exist_cannot_be_resumed
            a_change_of_settings_counts_from_the_next_turn
            a_request_refused_for_its_rate_is_made_again
            a_server_that_fails_ends_the_turn_but_not_the_session
            an_answer_that_is_cut_off_is_replaced_by_the_next
            an_answer_that_is_always_cut_off_ends_the_turn
            a_killed_program_is_reported
            hanging_up_ends_the_program
            the_tools_of_mia_can_be_used_at_once_and_without_approval
            a_call_that_mia_refuses_is_told
            the_models_on_offer_take_the_options_they_list
        }
        $crate::every_scenario! { $subject, pages =>
            a_page_is_used_and_the_user_takes_it_over
        }
        $crate::every_scenario! { $subject, missions =>
            a_goal_is_reached_with_a_member
            a_script_has_an_agent_look_again_at_what_another_has_changed
        }
    };
    ($subject:expr, $module:ident => $($scenario:ident)*) => {
        $(#[test]
        fn $scenario() {
            $crate::$module::$scenario(&$subject);
        })*
    };
}

/// The agent asked to use a tool. Gives its answer with this effect.
pub fn respond(session: &Session, inquiry: &Inquiry, effect: Effect) {
    let About::Tool { approvals, .. } = &inquiry.subject else {
        panic!("this is no request for approval: {inquiry:#?}");
    };
    let mut approvals = approvals.iter();
    let approval = approvals.find(|approval| approval.effect == effect);
    let approval = approval.expect("the agent takes this answer").id.clone();
    session
        .agent()
        .answer(&inquiry.id, Response::Approval(approval));
}

/// The tool calls in the transcript, by how they ended.
fn ends(updates: &[Update]) -> Vec<ToolEnd> {
    let end = |entry| match entry {
        Entry::Tool { end, .. } => Some(end),
        _ => None,
    };
    entries(updates).into_iter().filter_map(end).collect()
}

pub fn an_answer_is_streamed_and_then_recorded(subject: &Subject) {
    let bench = Bench::new(subject);
    let answer = Answer::new().think("Let me see.").text("Hello ");
    bench.mock.agent.push(answer.hold("seen").text("there."));
    let mut session = bench.open(bench.setup());

    let id = session.say("Say hello");
    let hello = Update::Writing(Passage::Text("Hello ".into()));
    let mut updates = session.until(|update| *update == hello);
    bench.mock.release("seen");
    updates.extend(session.turn());

    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(
        signals(&updates),
        [Signal::Working, Signal::Ended(Outcome::Completed)]
    );
    assert_eq!(
        entries(&updates),
        [
            Entry::Passage(Passage::Reasoning("Let me see.".into())),
            text("Hello there."),
            Entry::Ended {
                outcome: Outcome::Completed,
                usage: Some(Usage {
                    input: 100,
                    cached: 0,
                    output: 25
                }),
            },
        ]
    );
    let context = |update: &Update| match update {
        Update::Context(context) => Some(context.used),
        _ => None,
    };
    assert_eq!(updates.iter().rev().find_map(context), Some(125));
    assert!(mentions(&bench.mock.agent.requests()[0], "Say hello"));
}

pub fn a_picture_is_seen(subject: &Subject) {
    a_picture_is_seen_in(subject, Mode::Chat);
}

/// The model gets the picture itself, or can at least open its file.
pub fn a_picture_is_seen_in(subject: &Subject, mode: Mode) {
    let bench = Bench::new(subject);
    for text in ["A flag.", "The same one."] {
        bench.mock.agent.push(Answer::new().text(text));
    }
    let flag = RgbImage::from_fn(60, 40, |x, _| match x {
        0..20 => Rgb([0, 80, 160]),
        20..40 => Rgb([255, 255, 255]),
        _ => Rgb([220, 40, 50]),
    });
    let file = bench.private().join("flag.png");
    flag.save(&file).unwrap();
    let mut session = bench.open_in(mode, bench.setup());

    let abilities = bench.abilities(mode);
    session.show(&file, "What is this?", &abilities);
    session.turn();
    session.show(&file, "", &abilities);
    session.turn();

    let requests = bench.mock.agent.requests();
    let [first, second] = &requests[..] else {
        panic!("{requests:#?}");
    };
    assert!(mentions(first, "What is this?"), "{first:#?}");
    let path = file.to_str().unwrap();
    for (request, count) in [(first, 1), (second, 2)] {
        let seen = request.pictures();
        let seen = seen.iter().map(|it| image::load_from_memory(it).unwrap());
        assert!(seen.into_iter().all(|it| it.into_rgb8() == flag));
        let found = (request.pictures().len(), mentions(request, path));
        let is_seen = match abilities.takes_pictures {
            true => found.0 == count,
            false => found == (0, true),
        };
        assert!(is_seen, "{found:?} after {count} in {request:#?}");
    }
}

pub fn a_command_is_offered_and_run(subject: &Subject) {
    if let Some(file) = subject.command {
        is_offered_and_run(subject, "release", |bench| bench.folder.join(file));
    }
}

pub fn a_skill_is_offered_and_run(subject: &Subject) {
    let (file, name) = subject.skill;
    is_offered_and_run(subject, name, |bench| bench.folder.join(file));
}

pub fn a_skill_of_the_project_is_offered_to_a_bot_with_a_folder_of_its_own(subject: &Subject) {
    let (file, name) = subject.skill;
    is_offered_and_run(subject, name, |bench| bench.project().path().join(file));
}

/// The model gets what this file says, or can at least open it. It also gets what the user adds.
fn is_offered_and_run(subject: &Subject, name: &str, place: impl Fn(&Bench) -> PathBuf) {
    let bench = Bench::new(subject);
    bench.mock.agent.push(Answer::new().text("Released."));
    let file = place(&bench);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let description = "name: release\ndescription: Releases a version.";
    let task = "Write the notes for the version. $ARGUMENTS";
    fs::write(&file, format!("---\n{description}\n---\n{task}\n")).unwrap();

    let mut session = bench.try_open(Mode::Chat, bench.setup()).unwrap();
    let is_it = |command: &&AgentCommand| {
        command.name == name && command.description.contains("Releases a version.")
    };
    let found = |update: &Update| match update {
        Update::Commands(all) => all.iter().find(is_it).map(AgentCommand::written),
        _ => None,
    };
    let offered = session.until(|update| found(update).is_some());
    let written = offered.last().and_then(found).unwrap();
    let id = session.say(&format!("{written} It is 1.2"));
    let updates = session.turn();

    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(outcome(&updates), Outcome::Completed);
    assert!(entries(&updates).contains(&text("Released.")));
    let request = &bench.mock.agent.requests()[0];
    let is_told = mentions(request, "Write the notes for the version.");
    assert!(
        is_told || mentions(request, file.to_str().unwrap()),
        "{request:#?}"
    );
    assert!(mentions(request, "It is 1.2"), "{request:#?}");
}

pub fn the_conversation_is_compacted_when_the_user_wants_it(subject: &Subject) {
    let bench = Bench::new(subject);
    for _ in 0..2 {
        let answer = Answer::new().text("Much was said.");
        bench.mock.agent.push(answer);
    }
    for model in [&bench.mock.agent, &bench.mock.plain] {
        model.always(Answer::new().text(SUMMARY));
    }
    let mut session = bench.try_open(Mode::Chat, bench.setup()).unwrap();
    session.until(|update| offers(update, "/compact"));
    for words in ["Talk", "Talk more"] {
        session.say(words);
        session.turn();
    }

    let id = session.say("/compact");
    let updates = session.turn();

    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(outcome(&updates), Outcome::Completed, "{updates:#?}");
    let compacted = Entry::Notice(Notice::Compacted);
    assert!(entries(&updates).contains(&compacted), "{updates:#?}");
    session.say("Which was it?");
    session.turn();
    let requests = bench.mock.agent.requests();
    let last = requests.last().unwrap();
    assert!(mentions(last, "The user talked."), "{last:#?}");
}

/// Has every part that one of the agents insists on.
const SUMMARY: &str = "## Objective\n- The user talked.\n\n## Requirements\n- (none)\n\n\
    ## Decisions\n- (none)\n\n## Work State\n### Completed\n- (none)\n\n### Active\n- (none)\n\n\
    ### Blocked\n- (none)\n\n## Next Move\n1. (none)\n\n## Relevant Files\n- (none)\n\n\
    ## Important Context\n- (none)";

/// It needs no approval, because it is the user who wants it.
pub fn what_the_user_writes_for_the_shell_is_run(subject: &Subject) {
    let bench = Bench::new(subject);
    let model = &bench.mock.agent;
    model.always(Answer::new().text("I see."));
    let mut session = bench.open(bench.setup());

    let line = "echo $((6 * 7)) lines > made.txt; cat made.txt; exit 3";
    let id = session.run(line);
    let updates = session.turn();

    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(outcome(&updates), Outcome::Completed);
    let Entry::Tool { call, end, output } = &entries(&updates)[0] else {
        panic!("{updates:#?}");
    };
    assert_eq!((call.kind, &*call.title), (ToolKind::Run, line));
    assert_eq!(*end, ToolEnd::Failed);
    assert!(output.contains("42 lines"), "{output}");
    assert!(bench.folder.join("made.txt").exists());

    let hears = subject.hears_of_commands;
    let asked = model.requests().len();
    assert_eq!(asked, usize::from(hears == Hears::AtOnce));
    session.say("What was it?");
    session.turn();
    let requests = model.requests();
    let first_to_hear = requests.iter().position(|it| mentions(it, "42 lines"));
    assert_eq!(first_to_hear, (hears != Hears::Never).then_some(0));
}

pub fn a_command_of_the_user_can_be_stopped(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Gladly."));
    let mut session = bench.open(bench.setup());

    session.run("sleep 2; touch made.txt");
    session.until(|update| matches!(update, Update::Running(_)));
    session.agent().interrupt();
    let updates = session.turn();

    assert_eq!(outcome(&updates), Outcome::Interrupted);
    assert_eq!(ends(&updates), [ToolEnd::Canceled], "{updates:#?}");
    assert!(bench.mock.agent.requests().is_empty());
    session.say("Go on");
    assert_eq!(outcome(&session.turn()), Outcome::Completed);
    thread::sleep(Duration::from_secs(2));
    assert!(!bench.folder.join("made.txt").exists());
}

/// Whether this can now be written to the agent and means something to it.
pub fn offers(update: &Update, written: &str) -> bool {
    matches!(update, Update::Commands(all) if all.iter().any(|it| it.written() == written))
}

/// The user writes a command that only the agent's own interface has, or none at all. They hear so,
/// and the model does not hear of it.
pub fn goes_no_further(subject: &Subject, name: &str) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Hello."));
    let mut session = bench.try_open(Mode::Chat, bench.setup()).unwrap();
    session.until(|update| offers(update, "/model") || offers(update, "/models"));

    let id = session.say(&format!("/{name} now"));
    let updates = session.turn();

    assert!(taken(&updates, id).is_some(), "{updates:#?}");
    assert_eq!(outcome(&updates), Outcome::Completed);
    let notice = Entry::Notice(Notice::NoSuchCommand(name.into()));
    assert!(entries(&updates).contains(&notice), "{updates:#?}");
    session.say("Hello");
    assert_eq!(outcome(&session.turn()), Outcome::Completed);
    let requests = bench.mock.agent.requests();
    let [request] = &requests[..] else {
        panic!("{requests:#?}");
    };
    assert!(!mentions(request, &format!("/{name}")), "{request:#?}");
}

/// What the agent tells its provider about itself in one turn, request by request.
pub fn headers_of_a_turn(bench: &Bench, mode: Mode) -> Vec<BTreeMap<String, String>> {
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
    assert!(!requests.is_empty(), "{mode:?}");
    let headers = requests.into_iter().map(|request| request.http.headers);
    headers.collect()
}

/// The agent reads the files that the user names, before it asks its model.
pub fn a_file_that_the_user_names_is_read(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.push(Answer::new().text("They differ."));
    for (name, content) in [
        ("note.txt", "Forty-two lines."),
        ("a b.md", "Twelve words."),
    ] {
        fs::write(bench.folder.join(name), content).unwrap();
    }
    let mut session = bench.open(bench.setup());

    let named = ["note.txt", "a b.md"].map(|name| Prefix::At.before(name));
    session.say(&format!("Compare {}", named.join(" with ")));
    session.turn();

    let request = &bench.mock.agent.requests()[0];
    for words in ["Compare @note.txt", "Forty-two lines.", "Twelve words."] {
        assert!(mentions(request, words), "{words} is not in {request:#?}");
    }
}

pub fn a_file_the_agent_writes_is_shown_as_a_change(subject: &Subject) {
    let bench = Bench::new(subject);
    let file = bench.folder.join("hello.txt");
    let (tool, arguments) = (subject.write)(&file, "one\ntwo\n");
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Written."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::AcceptEdits;
    let mut session = bench.open(setup);

    session.say("Write a file");
    let updates = session.turn();

    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\n");
    let entries = entries(&updates);
    let [Entry::Tool { call, end, .. }, written, _] = &entries[..] else {
        panic!("{entries:#?}");
    };
    assert_eq!((call.kind, *end), (ToolKind::Edit, ToolEnd::Succeeded));
    assert!(call.title.ends_with("hello.txt"), "{}", call.title);
    let [change] = &call.changes[..] else {
        panic!("{call:#?}");
    };
    assert_eq!(change.kind, ChangeKind::Created);
    assert!(change.path.ends_with("hello.txt"), "{}", change.path);
    let lines: Vec<_> = change.hunks.iter().flat_map(|hunk| &hunk.lines).collect();
    assert_eq!(
        lines,
        [&Line::Added("one".into()), &Line::Added("two".into())]
    );
    assert_eq!(*written, text("Written."));
}

pub fn the_project_is_read_without_asking_and_changed_only_after_it(subject: &Subject) {
    let bench = Bench::new(subject);
    let project = bench.project();
    let (notes, made) = ("src/notes.txt", project.path().join("made.txt"));
    fs::create_dir(project.path().join("src")).unwrap();
    fs::write(project.path().join(notes), "Forty-two lines.\n").unwrap();
    let (read, notes) = (subject.read)(&project.path().join(notes));
    let (write, content) = (subject.write)(&made, "made\n");
    bench.mock.agent.push(Answer::new().call(read, notes));
    bench.mock.agent.push(Answer::new().call(write, content));
    bench
        .mock
        .agent
        .always(Answer::new().text("Read, and not changed."));
    let mut session = bench.open(bench.setup());

    session.say("Read it, then change it");
    let stops =
        |update: &Update| matches!(update, Update::Asking(_) | Update::Signal(Signal::Ended(_)));
    let mut updates = session.until(stops);
    let Some(Update::Asking(inquiry)) = updates.pop() else {
        panic!("it was changed without asking: {updates:#?}");
    };
    let About::Tool { call, .. } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    assert_eq!(call.kind, ToolKind::Edit, "{call:#?}");
    assert_eq!(ends(&updates), [ToolEnd::Succeeded], "{updates:#?}");
    assert!(mentions(
        &bench.mock.agent.requests()[1],
        "Forty-two lines."
    ));
    respond(&session, &inquiry, Effect::Deny);
    session.turn();
    assert!(!made.exists());
}

pub fn an_allowed_tool_runs(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) =
        (subject.shell)("echo done > made.txt && echo hello", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("It ran."));
    let mut session = bench.open(bench.setup());

    session.say("Run it");
    let (_, inquiry) = session.asks();
    let About::Tool { call, .. } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    assert_eq!(call.kind, ToolKind::Run);
    assert!(call.title.contains("made.txt"), "{}", call.title);
    assert!(!bench.folder.join("made.txt").exists());
    respond(&session, &inquiry, Effect::AllowOnce);
    let updates = session.turn();

    assert!(bench.folder.join("made.txt").exists());
    assert_eq!(
        signals(&updates),
        [
            Signal::Asking(Dialog::Approval),
            Signal::Working,
            Signal::Ended(Outcome::Completed)
        ]
    );
    let entries = entries(&updates);
    let [
        Entry::Answered {
            inquiry: answered, ..
        },
        Entry::Tool {
            call: ran,
            end,
            output,
        },
        said,
        _,
    ] = &entries[..]
    else {
        panic!("{entries:#?}");
    };
    assert_eq!(*answered, inquiry);
    assert_eq!((&ran.id, *end), (&call.id, ToolEnd::Succeeded));
    // Some agents say more about it.
    assert!(output.trim_end().ends_with("hello"), "{output}");
    assert_eq!(*said, text("It ran."));
}

pub fn a_denied_tool_does_not_run(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("echo done > made.txt", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    // Not every agent goes on after this.
    bench.mock.agent.always(Answer::new().text("Then not."));
    let mut session = bench.open(bench.setup());

    session.say("Run it");
    let (_, inquiry) = session.asks();
    respond(&session, &inquiry, Effect::Deny);
    let updates = session.turn();

    assert!(!bench.folder.join("made.txt").exists());
    assert_eq!(ends(&updates), [ToolEnd::Denied]);
    // An answer that comes too late, or twice, changes nothing.
    respond(&session, &inquiry, Effect::AllowOnce);
    bench.mock.agent.push(Answer::new().text("Still here."));
    session.say("Go on");
    let updates = session.turn();
    assert!(entries(&updates).contains(&text("Still here.")));
    assert!(!bench.folder.join("made.txt").exists());
}

pub fn what_is_allowed_for_the_session_is_not_asked_again(subject: &Subject) {
    let bench = Bench::new(subject);
    for _ in 0..2 {
        let (tool, arguments) = (subject.shell)("touch made.txt", PermissionMode::Ask);
        bench.mock.agent.push(Answer::new().call(tool, arguments));
    }
    bench.mock.agent.push(Answer::new().text("Twice."));
    let mut session = bench.open(bench.setup());

    session.say("Run it twice");
    let (_, inquiry) = session.asks();
    let About::Tool { approvals, .. } = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    let lasts = |effect| approvals.iter().any(|approval| approval.effect == effect);
    if !lasts(Effect::AllowForSession) {
        return;
    }
    respond(&session, &inquiry, Effect::AllowForSession);
    let updates = session.turn();

    let asked = |update: &Update| matches!(update, Update::Asking(_));
    assert!(!updates.iter().any(asked), "{updates:#?}");
    assert_eq!(ends(&updates), [ToolEnd::Succeeded; 2]);
}

pub fn a_question_is_answered(subject: &Subject) {
    let Some(question) = subject.question else {
        return;
    };
    let bench = Bench::new(subject);
    let (tool, arguments) = question("Which colour?", &["Red", "Blue"]);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Blue it is."));
    let mut session = bench.open(bench.setup());

    session.say("Ask me");
    let (_, inquiry) = session.asks();
    let About::Decisions(questions) = &inquiry.subject else {
        panic!("{inquiry:#?}");
    };
    let [question] = &questions[..] else {
        panic!("{questions:#?}");
    };
    assert_eq!(question.question, "Which colour?");
    let answers = question.answers.iter().map(|answer| &*answer.text);
    assert_eq!(answers.collect::<Vec<_>>(), ["Red", "Blue"]);
    let response = Response::Answers(vec![vec!["Blue".into()]]);
    session.agent().answer(&inquiry.id, response.clone());
    let updates = session.turn();

    assert_eq!(signals(&updates)[0], Signal::Asking(Dialog::Question));
    let entries = entries(&updates);
    assert_eq!(entries[0], Entry::Answered { inquiry, response });
    assert_eq!(entries[1], text("Blue it is."));
    assert!(mentions(&bench.mock.agent.requests()[1], "Blue"));
}

pub fn full_access_asks_nothing(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("echo done > made.txt", PermissionMode::FullAccess);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("It ran."));
    let mut session = bench.open(bench.setup());

    session.agent().change(Settings {
        permission: PermissionMode::FullAccess,
        ..Settings::default()
    });
    session.say("Run it");
    let updates = session.turn();

    assert_eq!(ends(&updates), [ToolEnd::Succeeded]);
    assert!(bench.folder.join("made.txt").exists());
}

pub fn what_the_user_says_during_a_turn_is_read_in_it(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("touch made.txt", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Both done."));
    let mut session = bench.open(bench.setup());

    session.say("Run it");
    let (_, inquiry) = session.asks();
    let second = session.say("And look at the tests");
    respond(&session, &inquiry, Effect::AllowOnce);
    let updates = session.turn();

    assert!(taken(&updates, second).is_some(), "{updates:#?}");
    let requests = bench.mock.agent.requests();
    assert_eq!(requests.len(), 2);
    assert!(mentions(&requests[1], "And look at the tests"));
}

pub fn mail_wakes_an_idle_agent_and_waits_for_a_working_one(subject: &Subject) {
    let bench = Bench::new(subject);
    bench
        .mock
        .agent
        .push(Answer::new().text("First ").hold("go").text("answer."));
    bench.mock.agent.push(Answer::new().text("Second answer."));
    let mut session = bench.open(bench.setup());

    let first = session.send("<mia-message> /clear one", Author::Other);
    let writing = |update: &Update| matches!(update, Update::Writing(_));
    let updates = session.until(writing);
    assert!(taken(&updates, first).is_some());
    let second = session.send("<mia-message> two", Author::Other);
    bench.mock.release("go");
    let updates = session.until(|update| *update == Update::Taken(second));
    assert!(entries(&updates).contains(&text("First answer.")));
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Completed);
    assert!(entries(&updates).contains(&text("Second answer.")));

    let requests = bench.mock.agent.requests();
    assert!(mentions(&requests[0], "<mia-message> /clear one"));
    assert!(mentions(&requests[1], "<mia-message> two"));
}

pub fn an_interrupt_ends_the_turn_and_drops_what_waits(subject: &Subject) {
    let bench = Bench::new(subject);
    bench
        .mock
        .agent
        .push(Answer::new().text("Half a sen").hold("never"));
    bench.mock.agent.always(Answer::new().text("Here I am."));
    let mut session = bench.open(bench.setup());

    session.say("Talk");
    session.until(|update| matches!(update, Update::Writing(_)));
    let waiting = session.say("And then this");
    session.agent().interrupt();
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Interrupted);
    assert_eq!(entries(&updates)[0], text("Half a sen"));
    // Some agents turn to it at once, and may just have begun.
    let has_begun = taken(&updates, waiting).is_some();

    session.say("Still there?");
    let after = session.turn();
    assert!(entries(&after).contains(&text("Here I am.")));
    assert_eq!(taken(&after, waiting), None, "{after:#?}");
    let requests = bench.mock.agent.requests();
    let last = requests.last().unwrap();
    assert!(mentions(last, "Still there?"));
    assert_eq!(mentions(last, "And then this"), has_begun);
}

pub fn an_interrupt_withdraws_an_open_inquiry(subject: &Subject) {
    let bench = Bench::new(subject);
    let (tool, arguments) = (subject.shell)("echo done > made.txt", PermissionMode::Ask);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    let mut session = bench.open(bench.setup());

    session.say("Run it");
    let (_, inquiry) = session.asks();
    session.agent().interrupt();
    let updates = session.turn();

    assert_eq!(outcome(&updates), Outcome::Interrupted);
    assert!(updates.contains(&Update::Withdrawn(inquiry.id)));
    assert_eq!(ends(&updates).len(), 1);
    assert_ne!(ends(&updates), [ToolEnd::Succeeded]);
    assert!(!bench.folder.join("made.txt").exists());
}

pub fn an_interrupt_stops_a_running_command(subject: &Subject) {
    let bench = Bench::new(subject);
    let command = "while true; do echo >> ticks; sleep 0.05; done";
    let (tool, arguments) = (subject.shell)(command, PermissionMode::FullAccess);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open(setup);
    let ticks = || fs::metadata(bench.folder.join("ticks")).map_or(0, |file| file.len());

    session.say("Run it");
    session.until(|update| matches!(update, Update::Running(_)));
    wait_until(|| ticks() > 0);
    session.agent().interrupt();
    let updates = session.turn();

    assert_eq!(outcome(&updates), Outcome::Interrupted);
    assert_eq!(ends(&updates), [ToolEnd::Canceled]);
    wait_until(|| {
        let before = ticks();
        thread::sleep(Duration::from_secs(1));
        ticks() == before
    });
}

pub fn a_conversation_goes_on_in_another_program(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.push(Answer::new().text("Noted."));
    bench.mock.agent.push(Answer::new().text("It was seven."));
    let mut setup = bench.setup();
    setup.instructions = "You are the first.".into();
    let mut session = bench.open(setup.clone());
    session.say("Remember the number seven");
    let updates = session.turn();
    let name = |update: &Update| match update {
        Update::NativeId(name) => Some(name.clone()),
        _ => None,
    };
    let name = updates.iter().find_map(name).expect("it has a name");

    setup.resume = Some(name.clone());
    setup.instructions = "You are the second.".into();
    let again = bench.try_open(Mode::Chat, setup.clone()).err();
    assert!(matches!(again, Some(OpenError::StillOpen)), "{again:?}");
    session.close();

    let mut session = bench.open(setup);
    session.say("Which was it?");
    let updates = session.turn();
    assert_eq!(entries(&updates)[0], text("It was seven."));
    let requests = bench.mock.agent.requests();
    let last = &requests[1];
    for words in ["Remember the number seven", "Noted.", "Which was it?"] {
        assert!(mentions(last, words), "{words}: {:#?}", last.messages);
    }
    assert!(mentions(&requests[0], "You are the first."));
    assert!(mentions(last, "You are the second."));
}

pub fn a_conversation_that_does_not_exist_cannot_be_resumed(subject: &Subject) {
    let bench = Bench::new(subject);
    let mut setup = bench.setup();
    setup.resume = Some(Uuid::new_v4().into());
    let error = bench.try_open(Mode::Chat, setup).err();
    assert!(
        matches!(error, Some(OpenError::ConversationLost)),
        "{error:?}"
    );
}

pub fn a_change_of_settings_counts_from_the_next_turn(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let [first, second] = subject.selections.map(|selection| selection());
    let settings = |selection: &_| Settings {
        selection: Clone::clone(selection),
        ..Settings::default()
    };
    let mut setup = bench.setup();
    setup.settings = settings(&first);
    let mut session = bench.open(setup);
    session.say("One");
    session.turn();
    session.agent().change(settings(&second));
    session.say("Two");
    session.turn();
    session.agent().change(Settings::default());
    session.say("Three");
    session.turn();

    let mut requests = bench.mock.agent.requests();
    // Some agents have the old model sum up before another takes over.
    requests.retain(|request| match request.messages.last() {
        Some(Message::User(text)) => ["One", "Two", "Three"].iter().any(|it| text.contains(it)),
        _ => true,
    });
    let asked: Vec<_> = requests
        .iter()
        .map(|request| (&request.model, (subject.options)(request)))
        .collect();
    let chosen = |selection: &mia_domain::Selection| {
        let option = selection.options.values().next().unwrap();
        json!(option)
    };
    assert_eq!(asked.len(), 3, "{asked:#?}");
    assert_eq!(asked[0].1, chosen(&first));
    assert_eq!(asked[1].1, chosen(&second));
    assert_ne!(asked[0].0, asked[1].0);
    assert!(![chosen(&first), chosen(&second)].contains(&asked[2].1));
}

pub fn a_request_refused_for_its_rate_is_made_again(subject: &Subject) {
    let bench = Bench::new(subject);
    let refusal = Failure::new(429, "Slow down").header("retry-after", "0");
    bench.mock.agent.push(refusal);
    bench.mock.agent.push(Answer::new().text("Now it works."));
    let mut session = bench.open(bench.setup());

    session.say("Say hello");
    let updates = session.turn();

    assert_eq!(outcome(&updates), Outcome::Completed);
    assert_eq!(entries(&updates)[0], text("Now it works."));
    if !subject.tells_of_retries {
        return;
    }
    let retry = updates.iter().find_map(|update| match update {
        Update::Retrying(retry) => Some(retry),
        _ => None,
    });
    let retry = retry.expect("the agent says that it tries again");
    assert_eq!(retry.attempt, 1);
    assert!(!retry.reason.is_empty());
}

pub fn a_server_that_fails_ends_the_turn_but_not_the_session(subject: &Subject) {
    let bench = Bench::new(subject);
    bench.mock.agent.always(Failure::new(503, "Out of order"));
    let mut session = bench.open(bench.setup());

    session.say("Say hello");
    let updates = session.turn();
    let Outcome::Failed {
        reason,
        retry_at: None,
    } = outcome(&updates)
    else {
        panic!("{updates:#?}");
    };
    assert!(reason.contains("Out of order"), "{reason}");
    // The reason is not repeated as if the agent had said it.
    assert_eq!(entries(&updates).len(), 1, "{updates:#?}");

    bench.mock.agent.push(Answer::new().text("Back again."));
    session.say("And now?");
    let updates = session.turn();
    assert_eq!(outcome(&updates), Outcome::Completed);
    assert_eq!(entries(&updates)[0], text("Back again."));
}

pub fn an_answer_that_is_cut_off_is_replaced_by_the_next(subject: &Subject) {
    let bench = Bench::new(subject);
    bench
        .mock
        .agent
        .push(Answer::new().text("Half a sen").cut());
    bench
        .mock
        .agent
        .push(Answer::new().text("The whole sentence."));
    let mut session = bench.open(bench.setup());

    session.say("Say something");
    let updates = session.turn();

    assert_eq!(outcome(&updates), Outcome::Completed);
    let mut entries = entries(&updates);
    if !subject.tells_of_retries {
        entries.retain(|entry| *entry != text("Half a sen"));
    }
    assert_eq!(entries[0], text("The whole sentence."));
    assert_eq!(entries.len(), 2, "{updates:#?}");
}

pub fn an_answer_that_is_always_cut_off_ends_the_turn(subject: &Subject) {
    let bench = Bench::new(subject);
    bench
        .mock
        .agent
        .always(Answer::new().text("Half a sen").cut());
    let mut session = bench.open(bench.setup());

    session.say("Say something");
    let updates = session.turn();

    let outcome = outcome(&updates);
    assert!(matches!(outcome, Outcome::Failed { .. }), "{outcome:?}");
}

pub fn a_killed_program_is_reported(subject: &Subject) {
    let bench = Bench::new(subject);
    bench
        .mock
        .agent
        .push(Answer::new().text("Half a sen").hold("never"));
    let mut session = bench.open(bench.setup());

    session.say("Say something");
    session.until(|update| matches!(update, Update::Writing(_)));
    bench.kill_agent();
    let updates = session.until(|update| *update == Update::Signal(Signal::Exited));

    let entries = entries(&updates);
    assert!(entries.contains(&text("Half a sen")), "{entries:#?}");
    let killed = |entry: &Entry| match entry {
        Entry::Notice(Notice::Crashed(crash)) => crash.code.is_none(),
        _ => false,
    };
    assert!(entries.iter().any(killed), "{entries:#?}");
    let ended = Entry::Ended {
        outcome: Outcome::Interrupted,
        usage: None,
    };
    assert_eq!(entries.last(), Some(&ended));
}

pub fn hanging_up_ends_the_program(subject: &Subject) {
    let bench = Bench::new(subject);
    bench
        .mock
        .agent
        .push(Answer::new().text("Half a sen").hold("never"));
    let mut session = bench.open(bench.setup());
    session.say("Say something");
    session.until(|update| matches!(update, Update::Writing(_)));

    let entries = entries(&session.close());
    // It ended because mia wanted it to, which is nothing to complain about.
    let notice = |entry: &Entry| matches!(entry, Entry::Notice(_));
    assert!(!entries.iter().any(notice), "{entries:#?}");
}

pub fn the_tools_of_mia_can_be_used_at_once_and_without_approval(subject: &Subject) {
    let bench = Bench::new(subject);
    let arguments = json!({"title": "Fix it", "done_means": "Tests pass"});
    let (tool, arguments) = (subject.tool_of_mia)("create_item", arguments);
    bench.mock.agent.push(Answer::new().call(&tool, arguments));
    bench.mock.agent.push(Answer::new().text("Tracked."));
    let mut session = bench.open(bench.setup());

    session.say("Track it");
    let (call, responder) = bench.called();
    let expected = Call::CreateItem {
        title: "Fix it".into(),
        done_means: "Tests pass".into(),
    };
    assert_eq!(call, expected);
    responder.send(ToolResult::ok("It is #12.")).unwrap();
    let updates = session.turn();

    let requests = bench.mock.agent.requests();
    assert!(requests[0].tools.contains(&tool), "{:?}", requests[0].tools);
    assert!(mentions(&requests[1], "It is #12."));
    // mia knows by itself what was done.
    let is_told = |entry: &Entry| matches!(entry, Entry::Tool { .. });
    assert!(!entries(&updates).iter().any(is_told), "{updates:#?}");
}

pub fn a_call_that_mia_refuses_is_told(subject: &Subject) {
    let bench = Bench::new(subject);
    let arguments = json!({"title": "Fix it", "done_means": "Tests pass"});
    let (tool, arguments) = (subject.tool_of_mia)("create_item", arguments);
    bench.mock.agent.push(Answer::new().call(&tool, arguments));
    bench.mock.agent.push(Answer::new().text("Too bad."));
    let mut session = bench.open(bench.setup());

    session.say("Track it");
    let (_, responder) = bench.called();
    responder.send(ToolResult::error("Not now.")).unwrap();
    let updates = session.turn();

    let entries = entries(&updates);
    let [Entry::Tool { call, end, output }, ..] = &entries[..] else {
        panic!("{entries:#?}");
    };
    assert_eq!(call.title, "mia: create_item");
    // Some agents put them into an order of their own.
    let mut input: Vec<_> = call.input.lines().collect();
    input.sort_unstable();
    assert_eq!(input, ["done_means: Tests pass", "title: Fix it"]);
    assert_eq!(*end, ToolEnd::Failed);
    assert!(output.contains("Not now."), "{output}");
}

pub fn the_models_on_offer_take_the_options_they_list(subject: &Subject) {
    let bench = Bench::new(subject);
    let folder = bench.private();
    let models = bench.agent.models(&bench.cli, &folder).unwrap();
    assert!(!models.is_empty());
    for selection in subject.selections {
        let selection = selection();
        let chosen = selection.model.clone().unwrap();
        let model = models.iter().find(|model| model.id == chosen);
        let model = model.unwrap_or_else(|| panic!("no {chosen} in {models:#?}"));
        assert!(model.options.is_some());
        assert_eq!(selection.problems(model), []);

        let options = model.options.as_ref().unwrap();
        let mut efforts = options.iter().filter(|option| option.sets_effort);
        let effort = efforts
            .next()
            .expect("the user can choose how hard it thinks");
        assert!(efforts.next().is_none());
        assert!(selection.options.contains_key(&effort.id), "{effort:?}");
        let OptionKind::Choice(levels) = &effort.kind else {
            panic!("no levels in {effort:?}");
        };
        let rank = |level: &Choice| LEVELS.iter().position(|known| *known == level.value);
        let ranks: Option<Vec<_>> = levels.iter().map(rank).collect();
        let ranks = ranks.unwrap_or_else(|| panic!("an unknown level in {levels:?}"));
        assert!(ranks.is_sorted(), "{levels:?}");
    }
}

/// What the makers of models call the levels of effort, from the least to the most.
const LEVELS: [&str; 8] = [
    "off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];
