//! Chat and Terminal, and what an agent is set to.

use jiff::Timestamp;
use mia_agents::{OpenError, Settings};
use mia_domain::*;
use mia_terminal::Key;
use serde_json::json;

use crate::{agent::*, bench::*};

#[test]
fn a_session_switches_its_mode_once_the_old_program_is_gone_and_keeps_its_whole_setup() {
    let bench = Bench::new();
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.agent.selection.model = Some("large".into());
    new.permission = PermissionMode::AcceptEdits;
    bench.does(SessionCommand::Start(new));
    let chat = bench.stage.enter();
    chat.tell(Update::NativeId("conversation-1".into()));
    bench.say(session, "Test it");
    chat.does();
    bench.sees_state(session, &SessionState::Idle(Some(Outcome::Completed)));

    let mode = Mode::Terminal;
    bench.does(SessionCommand::SwitchMode { session, mode });
    assert_eq!(chat.is_asked(), Asked::HangUp);
    a_while();
    assert!(bench.stage.is_empty());
    bench.say(session, "Commit it");
    chat.exits();

    let terminal = bench.stage.enter();
    assert_eq!(terminal.mode, Mode::Terminal);
    assert_eq!(terminal.setup.resume.as_deref(), Some("conversation-1"));
    let settings = &terminal.setup.settings;
    assert_eq!(settings.selection.model.as_deref(), Some("large"));
    assert_eq!(settings.permission, PermissionMode::AcceptEdits);
    let shown = follow(bench.engine.session(session));
    while shown.recv_timeout(PATIENCE).unwrap().terminal.is_none() {}
    assert_eq!(terminal.begins(), "Commit it");
}

#[test]
fn the_transcript_says_once_that_the_conversation_went_on_on_the_terminal() {
    let bench = Bench::new();
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.mode = Some(Mode::Terminal);
    bench.does(SessionCommand::Start(new));
    let terminal = bench.stage.enter();
    let shown = follow(bench.engine.session(session));
    while shown.recv_timeout(PATIENCE).unwrap().terminal.is_none() {}
    assert_eq!(bench.transcript(session), []);
    for text in ["Test it", "Commit it"] {
        bench.say(session, text);
        terminal.does();
    }
    let mut said = bench.reads(session, |entries| {
        let is_end = |entry: &&Entry| matches!(entry, Entry::Ended { .. });
        entries.iter().filter(is_end).count() == 2
    });
    said.retain(|entry| !matches!(entry, Entry::Ended { .. }));
    let expected = [
        Entry::Notice(Notice::OnTerminal),
        Entry::User("Test it".into()),
        Entry::User("Commit it".into()),
    ];
    assert_eq!(said, expected);
}

#[test]
fn a_session_at_work_does_not_switch_its_mode() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let switch = SessionCommand::SwitchMode {
        session,
        mode: Mode::Terminal,
    };
    bench.say(session, "Test it");
    let input = agent.is_sent();
    // The agent has not said yet that it has begun.
    assert_eq!(bench.tries(switch.clone()), Err(Refused::AtWork));
    agent.takes(&input);
    bench.sees_state(session, &SessionState::Working);
    assert_eq!(bench.tries(switch.clone()), Err(Refused::AtWork));
    agent.tell(Update::Signal(Signal::Asking(Dialog::Approval)));
    bench.sees_state(session, &SessionState::Asking(Dialog::Approval));
    assert_eq!(bench.tries(switch), Err(Refused::AtWork));
    assert!(agent.is_left_alone());
}

#[test]
fn a_stopped_session_starts_in_its_new_mode_when_it_is_needed() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    bench.does(SessionCommand::Stop(session));
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });
    let mode = Mode::Terminal;
    bench.does(SessionCommand::SwitchMode { session, mode });
    a_while();
    assert!(bench.stage.is_empty());
    bench.does(SessionCommand::Resume(session));
    assert_eq!(bench.stage.enter().mode, Mode::Terminal);
}

#[test]
fn a_new_session_follows_the_mode_chosen_for_its_agent_unless_the_agent_lacks_it() {
    let bench = Bench::new();
    let project = bench.project("work", true);
    let start = |agent_id: &str, mode| {
        let mut new = bench.new_session(project);
        new.agent = agent_of(agent_id);
        new.mode = mode;
        bench.tries(SessionCommand::Start(new))
    };
    assert_eq!(start(SCRIPTED, None), Ok(()));
    assert_eq!(bench.stage.enter().mode, Mode::Chat);

    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"mode": "Terminal"}),
    });
    assert_eq!(start(SCRIPTED, None), Ok(()));
    assert_eq!(bench.stage.enter().mode, Mode::Terminal);
    assert_eq!(start(OTHER, None), Ok(()));
    assert_eq!(bench.stage.enter().mode, Mode::Chat);
    let missing = Refused::Agent(Obstacle::NoSuchMode);
    assert_eq!(start(OTHER, Some(Mode::Terminal)), Err(missing));

    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"mode": "Terminal", "agents": {"scripted": {"mode": "Chat"}}}),
    });
    assert_eq!(start(SCRIPTED, None), Ok(()));
    assert_eq!(bench.stage.enter().mode, Mode::Chat);
}

#[test]
fn settings_that_make_no_sense_are_refused() {
    let bench = Bench::new();
    let wrong = bench.tries(Command::Set {
        name: Limits::NAME.into(),
        value: json!({"sessions": "many"}),
    });
    assert!(matches!(wrong, Err(Refused::WrongSetting(_))), "{wrong:?}");
    assert!(bench.now().settings.is_empty());
}

#[test]
fn an_agent_that_the_user_has_added_is_there_until_they_remove_it() {
    let bench = Bench::new();
    let own = CustomAgent {
        id: AgentId("own".into()),
        name: "Own".into(),
        program: "sh".into(),
        arguments: Vec::new(),
        mode: Mode::Terminal,
    };
    let none = AgentSettings::default();
    let settings = AgentSettings {
        custom: vec![own.clone()],
        ..none.clone()
    };
    let agents = || bench.engine.agents().wait().unwrap();
    let known = agents();

    let find = || bench.engine.find(own.id.clone()).wait();
    let set = |settings: &AgentSettings| {
        bench.does(Command::Set {
            name: AgentSettings::NAME.into(),
            value: json!(settings),
        });
    };
    let unknown = Refused::Agent(Obstacle::UnknownAgent("own".into()));
    assert_eq!(find(), Err(unknown.clone()));
    set(&settings);
    assert!(find().unwrap().program.ends_with("sh"));
    let added = agents().split_off(known.len());
    assert_eq!(added.len(), 1);
    assert_eq!((&added[0].id, &*added[0].name), (&own.id, "Own"));
    set(&none);
    assert_eq!(find(), Err(unknown));
    assert_eq!(agents(), known);
}

#[test]
fn a_session_takes_the_usual_model_of_its_agent_unless_it_has_its_own() {
    let bench = Bench::new();
    let project = bench.project("work", true);
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"agents": {SCRIPTED: {"selection": {"model": "large"}}}}),
    });
    for (own, expected) in [(None, "large"), (Some("small"), "small")] {
        let mut new = bench.new_session(project);
        new.agent.selection.model = own.map(Into::into);
        bench.does(SessionCommand::Start(new));
        let model = bench.stage.enter().setup.settings.selection.model;
        assert_eq!(model.as_deref(), Some(expected));
    }
}

#[test]
fn a_change_of_model_or_permission_reaches_the_running_agent_and_the_next_one() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let selection = Selection {
        model: Some("large".into()),
        ..Selection::default()
    };
    let permission = PermissionMode::FullAccess;
    bench.does(SessionCommand::Change {
        session,
        selection: selection.clone(),
        permission,
    });
    let settings = Settings {
        selection,
        permission,
    };
    assert_eq!(agent.is_asked(), Asked::Change(settings.clone()));

    bench.does(SessionCommand::Stop(session));
    agent.leaves();
    bench.does(SessionCommand::Resume(session));
    assert_eq!(bench.stage.enter().setup.settings, settings);
}

#[test]
fn an_agent_on_a_terminal_starts_again_to_change_its_settings() {
    let bench = Bench::new();
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.mode = Some(Mode::Terminal);
    bench.does(SessionCommand::Start(new));
    let agent = bench.stage.enter();
    bench.say(session, "Test it");
    agent.begins();
    bench.does(SessionCommand::Change {
        session,
        selection: Selection::default(),
        permission: PermissionMode::AcceptEdits,
    });
    assert!(matches!(agent.is_asked(), Asked::Change(_)));
    a_while();
    assert!(agent.is_left_alone());
    agent.ends(Outcome::Completed);
    agent.leaves();
    let settings = bench.stage.enter().setup.settings;
    assert_eq!(settings.permission, PermissionMode::AcceptEdits);
}

#[test]
fn an_agent_that_takes_new_settings_on_its_terminal_goes_on_with_them() {
    let bench = Bench::new();
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.agent = agent_of(SUPPLE);
    new.mode = Some(Mode::Terminal);
    bench.does(SessionCommand::Start(new));
    let agent = bench.stage.enter();
    bench.sees_state(session, &SessionState::Idle(None));
    let settings = Settings {
        permission: PermissionMode::AcceptEdits,
        ..Settings::default()
    };
    bench.does(SessionCommand::Change {
        session,
        selection: settings.selection.clone(),
        permission: settings.permission,
    });
    assert_eq!(agent.is_asked(), Asked::Change(settings));
    bench.say(session, "Test it");
    assert_eq!(agent.does(), "Test it");
    a_while();
    assert!(agent.is_left_alone());
}

#[test]
fn what_the_user_has_half_typed_on_a_terminal_is_not_lost_for_new_settings() {
    let bench = Bench::new();
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.mode = Some(Mode::Terminal);
    bench.does(SessionCommand::Start(new));
    let agent = bench.stage.enter();
    bench.terminal(session).type_text("Wait, I am just");
    bench.does(SessionCommand::Change {
        session,
        selection: Selection::default(),
        permission: PermissionMode::AcceptEdits,
    });
    assert!(matches!(agent.is_asked(), Asked::Change(_)));
    a_while();
    assert!(agent.is_left_alone());

    // The user sends it.
    agent.tell(Update::Signal(Signal::Working));
    agent.ends(Outcome::Completed);
    agent.leaves();
    drop(bench.stage.enter());
}

#[test]
fn an_agent_that_cannot_start_needs_the_user_and_is_tried_again_when_they_speak() {
    let bench = Bench::new();
    let new = bench.new_session(bench.project("work", true));
    let session = new.id;
    let refusal = OpenError::Refused("Not signed in".into());
    bench.stage.fail_next(refusal);
    bench.does(SessionCommand::Start(new));
    let obstacle = Obstacle::Refused("Not signed in".into());
    let failed = bench.sees_state(session, &SessionState::CannotStart(obstacle));
    assert!(failed.state.needs_user(Timestamp::now()));

    bench.say(session, "Test it");
    assert_eq!(bench.stage.enter().begins(), "Test it");
}

#[test]
fn a_lost_conversation_begins_anew_when_the_user_wants_to_go_on() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    agent.tell(Update::NativeId("conversation-1".into()));
    bench.does(SessionCommand::Stop(session));
    agent.leaves();
    bench.sees_state(session, &SessionState::Stopped { interrupted: false });
    bench.stage.fail_next(OpenError::ConversationLost);
    bench.does(SessionCommand::Resume(session));
    let lost = SessionState::CannotStart(Obstacle::ConversationLost);
    bench.sees_state(session, &lost);

    bench.does(SessionCommand::BeginAnew(session));
    let agent = bench.stage.enter();
    assert_eq!(agent.setup.resume, None);
    let again = bench.tries(SessionCommand::BeginAnew(session));
    assert_eq!(again, Err(Refused::AtWork));
}

#[test]
fn an_agent_that_ends_on_its_terminal_before_it_is_ready_leaves_its_last_words() {
    let bench = Bench::new();
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.mode = Some(Mode::Terminal);
    bench.stage.run_next("echo No such conversation; exit 3");
    bench.does(SessionCommand::Start(new));
    let crash = Crash {
        code: Some(3),
        words: "No such conversation".into(),
    };
    let crashed = SessionState::CannotStart(Obstacle::Crashed(crash));
    bench.sees_state(session, &crashed);
}

#[test]
fn an_agent_that_does_not_get_ready_on_its_terminal_needs_the_user() {
    let bench = Bench::new();
    bench.at("2026-07-01T10:00:00Z");
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.mode = Some(Mode::Terminal);
    bench.stage.run_next("read answer; echo Declined; exit 1");
    bench.does(SessionCommand::Start(new));
    let terminal = bench.terminal(session);
    bench.at("2026-07-01T10:00:59Z");
    let state = |workbench: &Workbench| workbench.session(session).unwrap().state.clone();
    assert_eq!(state(&bench.now()), SessionState::Starting);
    bench.at("2026-07-01T10:01:00Z");
    bench.sees_state(session, &SessionState::Unresponsive);

    // The user looks there, and does not want it.
    terminal.press(&Key::Enter.into());
    let crash = Crash {
        code: Some(1),
        words: "\nDeclined".into(),
    };
    let crashed = SessionState::CannotStart(Obstacle::Crashed(crash));
    bench.sees_state(session, &crashed);
}

#[test]
fn an_agent_that_does_not_begin_with_what_it_was_given_needs_the_user() {
    let bench = Bench::new();
    bench.at("2026-07-01T10:00:00Z");
    let mut new = bench.new_session(bench.project("work", true));
    let session = new.id;
    new.mode = Some(Mode::Terminal);
    bench.does(SessionCommand::Start(new));
    let agent = bench.stage.enter();
    bench.say(session, "Test it");
    let input = agent.is_sent();
    let ready = SessionState::Idle(None);
    let state = |workbench: &Workbench| workbench.session(session).unwrap().state.clone();

    // As long as the user is typing, it waits for them.
    let terminal = bench.terminal(session);
    terminal.type_text("half a");
    bench.at("2026-07-01T10:01:10Z");
    assert_eq!(state(&bench.now()), ready);
    terminal.press(&Key::Enter.into());
    agent.tell(Update::Signal(Signal::Working));
    agent.tell(Update::Signal(Signal::Ended(Outcome::Completed)));
    let over = SessionState::Idle(Some(Outcome::Completed));
    bench.sees_state(session, &over);

    bench.at("2026-07-01T10:02:09Z");
    assert_eq!(state(&bench.now()), over);
    bench.at("2026-07-01T10:02:10Z");
    assert_eq!(state(&bench.now()), SessionState::Unresponsive);
    agent.takes(&input);
    bench.sees_state(session, &SessionState::Working);
}

#[test]
fn a_permission_that_the_user_changes_in_the_agent_is_kept() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let permission = PermissionMode::AcceptEdits;
    agent.tell(Update::Permission(permission));
    bench.sees(|it| it.session(session).unwrap().permission == permission);
    bench.does(SessionCommand::Stop(session));
    // The agent is not told what it has said itself.
    assert_eq!(agent.is_asked(), Asked::HangUp);
    agent.exits();
    bench.does(SessionCommand::Resume(session));
    assert_eq!(bench.stage.enter().setup.settings.permission, permission);
}

#[test]
fn an_agent_that_is_not_installed_is_named() {
    let bench = Bench::new();
    let new = bench.new_session(bench.project("work", true));
    let session = new.id;
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"agents": {"scripted": {"program": "/nowhere/agent"}}}),
    });
    bench.does(SessionCommand::Start(new));
    let missing = Obstacle::NotInstalled("/nowhere/agent".into());
    bench.sees_state(session, &SessionState::CannotStart(missing));
}

#[test]
fn an_agent_says_which_models_it_has() {
    let bench = Bench::new();
    let models = |agent: &str| bench.engine.models(AgentId(agent.into())).wait();
    let offered = models(SCRIPTED).unwrap();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].id, "large");
    let unknown = Refused::Agent(Obstacle::UnknownAgent("nobody".into()));
    assert_eq!(models("nobody"), Err(unknown));
}

#[test]
fn an_agent_is_found_where_the_user_has_it() {
    let bench = Bench::new();
    let find = |agent: &str| bench.engine.find(AgentId(agent.into())).wait();
    let found = find(SCRIPTED).unwrap();
    assert!(found.program.ends_with("git") && found.program.is_absolute());
    assert!(found.version > Some(Version(1, 0, 0)));

    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"agents": {"scripted": {"program": "/nowhere/agent"}}}),
    });
    let missing = Refused::Agent(Obstacle::NotInstalled("/nowhere/agent".into()));
    assert_eq!(find(SCRIPTED), Err(missing));
    let unknown = Refused::Agent(Obstacle::UnknownAgent("nobody".into()));
    assert_eq!(find("nobody"), Err(unknown));
}
