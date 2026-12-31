//! Any program as an agent on a terminal, played by small scripts.

use std::{
    cell::OnceCell,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use mia_agents::{
    Author, Cli, Connection, Input, Leash, Mia, OpenError, Settings, Setup, View, custom,
};
use mia_domain::{AgentId, CustomAgent, Dialog, Mode, Outcome, Signal, TrustedFolder, Update};
use mia_terminal::{Key, Palette, Size, Terminal};
use tempfile::TempDir;
use uuid::Uuid;

/// Far more than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

/// `status` declares a state, and `hear` waits for a line and keeps it.
const WORDS: &str = r#"
    status() { printf '\033]7501;state=%s\033\\' "$1"; }
    hear() { read -r line; printf '%s\n' "$line" >> "$HEARD"; }
    printf '\033[?2004h'
"#;

struct Session {
    connection: Box<dyn Connection>,
    updates: Receiver<Update>,
    terminal: Arc<Terminal>,
    heard: PathBuf,
    _folder: TempDir,
}

fn try_open(script: &str, resume: Option<&str>) -> Result<Session, OpenError> {
    let agent = custom(CustomAgent {
        id: AgentId(Uuid::new_v4().to_string()),
        name: "Own".into(),
        program: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/agent.sh").into(),
        arguments: vec!["--own".into()],
        mode: Mode::Terminal,
    });
    let folder = tempfile::tempdir().unwrap();
    let heard = folder.path().join("heard");
    let environment = vec![
        ("SCRIPT".into(), format!("{WORDS}{script}")),
        ("HEARD".into(), heard.to_str().unwrap().into()),
    ];
    let cli = Cli::find(&agent.profile(), None, environment).unwrap();
    let setup = Setup {
        folder: TrustedFolder::made_by_mia(folder.path()),
        project: None,
        private: folder.path().into(),
        resume: resume.map(Into::into),
        settings: Settings::default(),
        instructions: String::new(),
        mia: Mia {
            program: "/bin/mia".into(),
            access: [("MIA_SOCKET", "/run/mia".into()), ("MIA_TOKEN", "t".into())],
        },
        leash: Leash::default(),
    };
    let (sender, updates) = mpsc::channel();
    let hand_on = move |update| {
        let _ = sender.send(update);
    };
    let terminal = OnceCell::new();
    let start = |command| {
        let started = Terminal::spawn(&command, Size::default(), Palette::dark())?;
        Ok(terminal.get_or_init(|| Arc::new(started)).clone())
    };
    let connection = agent.open(&cli, setup, View::Terminal(&start), Box::new(hand_on))?;
    Ok(Session {
        connection,
        updates,
        terminal: terminal.into_inner().unwrap(),
        heard,
        _folder: folder,
    })
}

fn open(script: &str) -> Session {
    try_open(script, None).unwrap()
}

impl Session {
    fn send(&self, text: &str, author: Author) -> Update {
        let id = Uuid::new_v4().into();
        self.connection.send(Input::new(id, text.into(), author));
        Update::Taken(id)
    }

    /// The user types this and presses Enter.
    fn types(&self, text: &str) {
        self.terminal.type_text(text);
        self.terminal.press(&Key::Enter.into());
    }

    /// Everything up to and including this update.
    #[track_caller]
    fn until(&mut self, last: &Update) -> Vec<Update> {
        let mut updates = Vec::new();
        while updates.last() != Some(last) {
            match self.updates.recv_timeout(PATIENCE) {
                Ok(update) => updates.push(update),
                Err(error) => panic!("{error}, after {updates:#?}"),
            }
        }
        updates
    }

    /// Waits until the program has got this many lines, and returns them.
    #[track_caller]
    fn heard(&self, count: usize) -> Vec<String> {
        let end = Instant::now() + PATIENCE;
        loop {
            let heard = fs::read_to_string(&self.heard).unwrap_or_default();
            if heard.lines().count() >= count {
                return heard.lines().map(Into::into).collect();
            }
            assert!(Instant::now() < end, "only {heard:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

const STARTED: Update = Update::Signal(Signal::Started);
const READY: Update = Update::Signal(Signal::Ready);
const WORKING: Update = Update::Signal(Signal::Working);
const DONE: Update = Update::Signal(Signal::Ended(Outcome::Completed));
const EXITED: Update = Update::Signal(Signal::Exited);

#[test]
fn a_program_that_declares_nothing_is_left_alone() {
    let mut session = open(r#"printf '%s\n' "$1 $MIA_TOKEN" >> "$HEARD"; hear"#);
    assert_eq!(session.heard(1), ["--own t"]);
    // Nobody knows what Enter would do there now.
    session.send("Hello", Author::User);
    session.send("<mia-message>", Author::Other);
    session.types("by hand");
    assert_eq!(session.until(&EXITED), [STARTED, EXITED]);
    assert_eq!(session.heard(2)[1], "by hand");
}

#[test]
fn a_program_that_declares_what_it_does_is_told_things() {
    let turn = "hear; status working; status done;";
    let mut session = open(&format!("status idle; {turn} {turn} read -r end"));
    let mail = session.send("<mia-message>", Author::Other);
    let words = session.send("Hello", Author::User);
    let expected = [STARTED, READY, mail, WORKING, DONE, words, WORKING, DONE];
    assert_eq!(session.until(&DONE), expected[..5]);
    assert_eq!(session.until(&DONE), expected[5..]);
    let heard = session.heard(2);
    assert!(heard[0].contains("<mia-message>"), "{heard:?}");
    assert!(heard[1].contains("Hello"), "{heard:?}");
}

#[test]
fn each_picture_is_a_paste_of_its_own_before_the_words() {
    let session = open("status idle; hear");
    let pictures = ["/data/a.png", "/data/b.jpg"].map(PathBuf::from);
    session.connection.send(Input {
        pictures: pictures.into(),
        ..Input::new(Uuid::new_v4().into(), "Which is it?".into(), Author::User)
    });
    let pasted = ["/data/a.png", "/data/b.jpg", "Which is it?"];
    let pasted = pasted.map(|text| format!("\u{1b}[200~{text}\u{1b}[201~"));
    assert_eq!(session.heard(1), [pasted.concat()]);
}

#[test]
fn what_the_user_answers_in_a_dialog_is_no_draft() {
    let mut session = open(
        "status idle; hear; status working; status blocked:kind=permission; hear; \
         status working; status done; hear; status working; status done; read -r end",
    );
    session.until(&READY);
    session.types("Go");
    session.until(&Update::Signal(Signal::Asking(Dialog::Approval)));
    session.types("y");
    session.until(&DONE);
    let mail = session.send("<mia-message>", Author::Other);
    assert!(session.until(&DONE).contains(&mail));
}

#[test]
fn what_the_user_answers_before_the_agent_is_ready_is_no_draft() {
    // Nobody but the user knows that it asks something first.
    let mut session = open("hear; status idle; hear; status working; status done; read -r end");
    session.types("y");
    session.until(&READY);
    session.send("Hello", Author::User);
    session.until(&DONE);
    let heard = session.heard(2);
    assert!(heard[1].contains("Hello"), "{heard:?}");
}

#[test]
fn a_draft_from_before_a_dialog_is_still_one() {
    let mut session = open(
        "status idle; hear; status working; hear; status blocked:kind=permission; hear; \
         status working; status done; hear",
    );
    session.until(&READY);
    session.types("Go");
    session.until(&WORKING);
    // It is meant for later.
    session.types("draft");
    session.until(&Update::Signal(Signal::Asking(Dialog::Approval)));
    session.types("y");
    session.until(&DONE);
    session.send("<mia-message>", Author::Other);
    session.types("by hand");
    assert_eq!(session.heard(4), ["Go", "draft", "y", "by hand"]);
}

#[test]
fn a_sign_in_that_is_needed_for_a_moment_is_not_asked_for() {
    let mut session = open("status blocked:kind=auth; sleep 0.1; status idle; read -r end");
    assert_eq!(session.until(&READY), [STARTED, READY]);
    let mut session = open("status blocked:kind=auth; read -r end");
    let asking = Update::Signal(Signal::Asking(Dialog::Question));
    assert_eq!(session.until(&asking).len(), 3);
}

#[test]
fn a_conversation_that_nobody_can_name_does_not_go_on() {
    let error = try_open("status idle; read -r end", Some("c1")).map(|_| ());
    assert!(
        matches!(error, Err(OpenError::ConversationLost)),
        "{error:?}"
    );
}
