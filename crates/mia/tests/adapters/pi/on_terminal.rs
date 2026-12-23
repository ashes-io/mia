//! What only Pi does while the user works in its own interface.

use std::{
    fs::{self, Permissions},
    os::unix::{
        fs::{PermissionsExt as _, symlink},
        net::UnixListener,
    },
    path::PathBuf,
};

use mia_agents::{Author, Setup};
use mia_bridge::Bridge;
use mia_domain::{
    Dialog, Entry, Inquiry, Mode, Outcome, PermissionMode, Role, Signal, Subject as About, Update,
    Usage,
};
use mia_terminal::Key;
use mock_api::Answer;
use serde_json::json;
use uuid::Uuid;

use super::{MESSAGES, install, question, selection, shell};
use crate::{
    bench::*,
    on_terminal::{begin, native_id},
};

/// What the user has to decide on the terminal, as mia is told it.
#[track_caller]
fn words(inquiry: &Inquiry) -> &str {
    let About::Elsewhere {
        words: Some(words), ..
    } = &inquiry.subject
    else {
        panic!("{inquiry:#?}");
    };
    words
}

/// Has the model run this command in its next turn.
fn runs(bench: &Bench, command: &str) {
    let (tool, arguments) = shell(command);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
}

#[test]
fn an_approval_on_the_terminal_can_be_denied_or_hold_for_the_whole_conversation() {
    let bench = Bench::new(&MESSAGES);
    for command in ["touch no.txt", "echo >> yes.txt", "echo >> yes.txt"] {
        runs(&bench, command);
    }
    bench.mock.agent.push(Answer::new().text("Done."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Run them");
    let (_, first) = session.asks();
    assert_eq!(words(&first), "bash: touch no.txt");
    session.press(Key::Escape);
    let (_, second) = session.asks();
    assert_eq!(words(&second), "bash: echo >> yes.txt");
    session.press(Key::Down);
    session.press(Key::Enter);
    let updates = session.turn();

    assert!(!updates.iter().any(|it| matches!(it, Update::Asking(_))));
    assert!(mentions(
        &bench.mock.agent.requests()[1],
        "The user denied this."
    ));
    assert!(!bench.folder.join("no.txt").exists());
    let made = fs::read_to_string(bench.folder.join("yes.txt")).unwrap();
    assert_eq!(made, "\n\n");
}

#[test]
fn pi_declares_what_it_does_even_if_the_user_has_switched_that_off() {
    let mut bench = Bench::new(&MESSAGES);
    let off = ("PI_PROGRAM_STATUS".into(), "0".into());
    bench.cli.environment.push(off);
    // It waits until Pi is ready.
    bench.open_in(Mode::Terminal, bench.setup());
}

#[test]
fn nothing_in_a_command_is_hidden_from_the_user_who_allows_it() {
    let bench = Bench::new(&MESSAGES);
    runs(&bench, "echo \u{1b}[8mrm\u{202e}");
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Run it");
    let (_, inquiry) = session.asks();
    assert_eq!(words(&inquiry), r"bash: echo \u{1b}[8mrm\u{202e}");
}

#[test]
fn the_user_answers_in_words_of_their_own_on_the_terminal() {
    let bench = Bench::new(&MESSAGES);
    let (tool, arguments) = question("Which colour?", &["Red", "Blue"]);
    bench.mock.agent.push(Answer::new().call(tool, arguments));
    bench.mock.agent.push(Answer::new().text("Green it is."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());

    session.enter("Ask me");
    let (_, inquiry) = session.asks();
    assert_eq!(words(&inquiry), "Which colour?");
    for key in [Key::Down, Key::Down, Key::Enter] {
        session.press(key);
    }
    session.asks();
    session.enter("Green");
    session.turn();
    assert!(mentions(&bench.mock.agent.requests()[1], "Green"));
}

#[test]
fn a_turn_on_the_terminal_says_what_it_used() {
    let bench = Bench::new(&MESSAGES);
    runs(&bench, "true");
    bench.mock.agent.push(Answer::new().text("Done."));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let mut session = bench.open_in(Mode::Terminal, setup);

    session.enter("Run it");
    let updates = session.until(|update| matches!(update, Update::Entry(_)));

    let [Entry::Ended { outcome, usage }] = &entries(&updates)[..] else {
        panic!("{updates:#?}");
    };
    assert_eq!(*outcome, Outcome::Completed);
    let expected = Usage {
        input: 200,
        cached: 0,
        output: 50,
    };
    assert_eq!(*usage, Some(expected));
    let context = updates.iter().find_map(|update| match update {
        Update::Context(context) => Some(context),
        _ => None,
    });
    assert_eq!(context.unwrap().model, "anthropic-messages/usual");
}

#[test]
fn mia_changes_the_settings_of_a_pi_on_the_terminal() {
    let bench = Bench::new(&MESSAGES);
    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.agent().change(mia_agents::Settings {
        permission: PermissionMode::FullAccess,
        selection: selection("anthropic-messages/large", "high"),
    });
    // Goes the same way, so the settings have arrived when it has.
    session.send("<mia-message>", Author::Other);
    session.turn();
    let request = &bench.mock.agent.requests()[0];
    assert_eq!(request.model, "large");
    assert_eq!((MESSAGES.options)(request), json!("high"));

    // Pi begins anew with mia's extension there, but not with its settings.
    session.enter("/new");
    session.until(|update| *update == Update::Signal(Signal::Ready));
    runs(&bench, "touch made.txt");
    bench.mock.agent.push(Answer::new().text("Done."));
    session.enter("Run it");
    let updates = session.turn();
    assert!(!updates.iter().any(|it| matches!(it, Update::Asking(_))));
    assert!(bench.folder.join("made.txt").exists());
}

#[test]
fn a_dialog_outside_of_a_turn_is_no_turn_and_holds_mail_up_only_while_it_is_open() {
    let bench = Bench::new(&MESSAGES);
    install(
        &bench,
        r#"export default (pi) => pi.registerCommand("ask", { handler: async (_, { ui }) => {
            await ui.confirm("Really?", "It takes a while.");
        }})"#,
    );
    bench.mock.agent.push(Answer::new().text("Read."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("/ask");
    let (_, inquiry) = session.asks();
    assert_eq!(words(&inquiry), "Really?");
    let mail = session.send("<mia-message>", Author::Other);
    session.press(Key::Enter);
    let updates = session.turn();
    assert!(taken(&updates, mail).is_some(), "{updates:#?}");
    let expected = [
        Signal::Asking(Dialog::Approval),
        Signal::Ready,
        Signal::Working,
        Signal::Ended(Outcome::Completed),
    ];
    assert_eq!(signals(&updates), expected);
}

/// Stands between mia and its extension, which does not listen until this is opened.
struct Gate(PathBuf);

impl Gate {
    fn new(bench: &Bench, setup: &mut Setup) -> Self {
        let mia = setup.mia.program.display();
        let script = format!(
            r#"if [ "$2" = --wait ]; then
                echo >> "$0.asked"
                until [ -e "$0.open" ]; do sleep 0.02; done
            fi
            exec {mia} "$@""#
        );
        setup.mia.program = stand_in(bench, &script);
        Self(setup.mia.program.clone())
    }

    /// Lets the orders through, and waits until the extension has carried them out.
    #[track_caller]
    fn open(&self) {
        let asked = || fs::read_to_string(self.0.with_extension("asked")).unwrap();
        assert_eq!(asked().lines().count(), 1);
        fs::write(self.0.with_extension("open"), "").unwrap();
        wait_until(|| asked().lines().count() > 1);
    }
}

#[test]
fn mia_can_stop_a_turn_that_waits_for_the_user() {
    let bench = Bench::new(&MESSAGES);
    // Closing its dialog does not stop the turn.
    install(
        &bench,
        r#"export default (pi) => pi.on("tool_call", async (_, { ui }) => {
            if (!(await ui.confirm("Sure?", ""))) return { block: true, reason: "Not now" };
        })"#,
    );
    runs(&bench, "touch made.txt");
    bench.mock.agent.always(Answer::new().hold("never"));
    let mut setup = bench.setup();
    setup.settings.permission = PermissionMode::FullAccess;
    let gate = Gate::new(&bench, &mut setup);
    let mut session = bench.open_in(Mode::Terminal, setup);
    session.enter("Run it");
    session.asks();
    session.agent().interrupt();
    // The dialog is closed, and the turn goes on.
    bench.mock.agent.wait_for(2);
    gate.open();
    let updates = session.turn();
    let stopped = Signal::Ended(Outcome::Interrupted);
    assert_eq!(signals(&updates).last(), Some(&stopped));
    assert!(!bench.folder.join("made.txt").exists());
}

#[test]
fn stopping_a_turn_does_not_stop_the_next_one() {
    let bench = Bench::new(&MESSAGES);
    let mut setup = bench.setup();
    let gate = Gate::new(&bench, &mut setup);
    let mut session = bench.open_in(Mode::Terminal, setup);
    begin(&mut session, &bench, "Talk", "never");
    session.agent().interrupt();
    let stopped = Signal::Ended(Outcome::Interrupted);
    assert_eq!(signals(&session.turn()).last(), Some(&stopped));

    begin(&mut session, &bench, "Talk again", "go");
    session.agent().change(mia_agents::Settings {
        permission: PermissionMode::FullAccess,
        ..Default::default()
    });
    gate.open();
    bench.mock.release("go");
    let done = Signal::Ended(Outcome::Completed);
    assert_eq!(signals(&session.turn()).last(), Some(&done));
}

#[test]
fn the_user_goes_back_to_an_old_conversation_on_the_terminal() {
    let bench = Bench::new(&MESSAGES);
    install(
        &bench,
        // What `/resume` does once the user has picked one.
        r#"const files = (globalThis.files ??= []);
        export default (pi) => {
            pi.on("session_start", (_, ctx) => files.push(ctx.sessionManager.getSessionFile()));
            pi.registerCommand("back", { handler: (_, ctx) => ctx.switchSession(files[0]) });
        }"#,
    );
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut session = bench.open_in(Mode::Terminal, bench.setup());
    session.enter("Remember the number seven");
    let first = native_id(&session.turn()).unwrap();
    session.enter("/new");
    session.until(|update| *update == Update::Signal(Signal::Ready));
    session.enter("Something else");
    assert_ne!(native_id(&session.turn()).unwrap(), first);

    session.enter("/back");
    // Known before anything is said there.
    session.until(|update| *update == Update::NativeId(first.clone()));
    session.enter("Which was it?");
    session.turn();
    let requests = bench.mock.agent.requests();
    assert!(mentions(requests.last().unwrap(), "the number seven"));
}

/// The user works with Pi as if there was no mia. It still asks before it does anything.
#[track_caller]
fn works_on_a_terminal_without_mia(bench: &Bench, session: &mut Session) {
    runs(bench, "touch made.txt");
    bench.mock.agent.push(Answer::new().text("Done."));
    session.enter("Run it");
    session.asks();
    assert!(!bench.folder.join("made.txt").exists());
    session.press(Key::Enter);
    let updates = session.turn();
    let done = Signal::Ended(Outcome::Completed);
    assert_eq!(signals(&updates).last(), Some(&done));
    assert!(bench.folder.join("made.txt").exists());
}

#[test]
fn pi_works_on_a_terminal_without_the_program_of_mia() {
    let bench = Bench::new(&MESSAGES);
    let mut setup = bench.setup();
    setup.mia.program = bench.home.join("missing");
    let mut session = bench.open_in(Mode::Terminal, setup);
    works_on_a_terminal_without_mia(&bench, &mut session);
}

/// Makes a program that takes the place of mia's.
fn stand_in(bench: &Bench, script: &str) -> PathBuf {
    let program = bench.home.join("stand-in");
    fs::write(&program, format!("#!/bin/sh\n{script}")).unwrap();
    fs::set_permissions(&program, Permissions::from_mode(0o755)).unwrap();
    program
}

#[test]
fn a_conversation_becomes_known_even_if_the_first_report_is_lost() {
    let bench = Bench::new(&MESSAGES);
    bench.mock.agent.push(Answer::new().text("Fine."));
    let mut setup = bench.setup();
    let mia = setup.mia.program.display();
    let script = format!(
        r#"[ "$2" = Report ] && mkdir "$0.lost" && exit
        exec {mia} "$@""#
    );
    setup.mia.program = stand_in(&bench, &script);
    let mut session = bench.open_in(Mode::Terminal, setup);
    session.enter("Hello");
    session.until(|update| matches!(update, Update::NativeId(_)));
}

#[test]
fn pi_works_on_a_terminal_when_the_program_of_mia_hangs() {
    let bench = Bench::new(&MESSAGES);
    let mut setup = bench.setup();
    setup.mia.program = stand_in(&bench, "trap '' TERM\nexec sleep 1000");
    let mut session = bench.open_in(Mode::Terminal, setup);
    works_on_a_terminal_without_mia(&bench, &mut session);
}

#[test]
fn pi_works_on_a_terminal_when_mia_does_not_answer_on_its_socket() {
    let bench = Bench::new(&MESSAGES);
    let socket = bench.home.join("silent");
    let _listener = UnixListener::bind(&socket).unwrap();
    let mut setup = bench.setup();
    setup.mia.access[0].1 = socket.to_str().unwrap().into();
    let mut session = bench.open_in(Mode::Terminal, setup);
    works_on_a_terminal_without_mia(&bench, &mut session);
}

#[test]
fn pi_works_on_a_terminal_when_mia_hangs_up() {
    let bench = Bench::new(&MESSAGES);
    let (sender, requests) = std::sync::mpsc::channel();
    let bridge = Bridge::open(&bench.home.join("run"), move |request| {
        let _ = sender.send(request);
    });
    let bridge = bridge.unwrap();
    let mut setup = bench.setup();
    let bot = Role::Home(Uuid::from_u128(1).into());
    setup.mia.access = bridge.grant(Uuid::from_u128(2).into(), bot);
    let mut session = bench.open_in(Mode::Terminal, setup);
    // The hook that waits for orders.
    let waiting = requests.recv_timeout(PATIENCE).unwrap();
    drop(bridge);
    works_on_a_terminal_without_mia(&bench, &mut session);
    drop(waiting);
}

#[test]
fn mail_arrives_on_a_terminal_once_mia_can_be_reached() {
    let bench = Bench::new(&MESSAGES);
    bench.mock.agent.always(Answer::new().text("Fine."));
    let mut setup = bench.setup();
    let missing = bench.home.join("later");
    let socket = std::mem::replace(&mut setup.mia.access[0].1, missing.to_str().unwrap().into());
    let mut session = bench.open_in(Mode::Terminal, setup);
    // Long enough for Pi to have looked for mia in vain.
    session.enter("Hello");
    session.turn();
    let mail = session.send("<mia-message>", Author::Other);
    symlink(socket, missing).unwrap();
    let updates = session.turn();
    assert!(taken(&updates, mail).is_some(), "{updates:#?}");
}
