//! Bots, and the Home in which each of them talks to the user.

use crate::{agent::*, bench::*};
use mia_domain::*;

#[test]
fn a_bot_has_a_home_at_once_and_its_agent_starts_with_the_first_word() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let home = bench.now().home(space(bot)).unwrap().id;
    assert!(bench.stage.is_empty());
    bench.tell(bot, "Hello");
    let agent = bench.stage.enter();
    assert_eq!(agent.does(), "Hello");
    bench.tell(bot, "And now?");
    assert_eq!(agent.does(), "And now?");

    let workbench = bench.now();
    let [session] = &workbench.sessions[..] else {
        panic!("a bot has one Home");
    };
    assert_eq!(session.id, home);
    let home = session;
    assert_eq!(
        (&home.agent, home.permission),
        (&agent_of(SCRIPTED), PermissionMode::Ask)
    );
    let folder = bench.engine.space_folder(space(bot)).wait().unwrap();
    assert_eq!(agent.setup.folder.path(), folder.path());
}

#[test]
fn a_bot_knows_who_it_is_and_what_it_has_noted() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let folder = bench.engine.space_folder(space(bot)).wait().unwrap();
    let identity = folder.read(&BotFile::Identity).unwrap();
    assert_eq!(identity.as_deref(), Some("Never push to main."));
    let mut notes = "- 2026-12-01: The tests need a display.\n".repeat(300);
    notes.insert_str(0, "- The user prefers short answers.\n");
    notes.push_str("- 2026-12-30: Newest note stays visible.\n");
    bench.does(BotCommand::Write {
        space: space(bot),
        file: BotFile::Memory,
        seen: None,
        text: notes,
    });
    bench.does(BotCommand::Write {
        space: space(bot),
        file: BotFile::Topic("releases".into()),
        seen: None,
        text: "Later".into(),
    });

    bench.tell(bot, "Hello");
    let instructions = bench.stage.enter().setup.instructions;
    for expected in [
        "You are Ada",
        "engineer. Keeps the decoder fast.",
        "Never push to main.",
        "The user prefers short answers.",
        "Newest note stays visible.",
        "releases",
    ] {
        assert!(
            instructions.contains(expected),
            "no {expected}: {instructions}"
        );
    }
    // Memory grows without end, and instructions keep both head and tail within budget.
    assert_eq!(
        instructions.matches("The tests need a display.").count(),
        18
    );
}

#[test]
fn a_bot_knows_which_language_the_user_reads() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    bench.does(Command::Set {
        name: "window".into(),
        value: serde_json::json!({"language": "Chinese"}),
    });
    bench.tell(bot, "Hello");
    let instructions = bench.stage.enter().setup.instructions;
    assert!(instructions.contains("Mia itself speaks 简体中文"));
}

#[test]
fn a_paused_bot_runs_nothing() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    bench.tell(bot, "Hello");
    let agent = bench.stage.enter();
    agent.begins();
    let home = bench.home(bot);
    bench.does(BotCommand::Pause { bot, paused: true });
    agent.leaves();
    bench.sees_state(home, &SessionState::Stopped { interrupted: true });

    let words = "Go on".into();
    let tell = BotCommand::Tell {
        space: space(bot),
        words,
    };
    assert_eq!(bench.tries(tell), Err(Refused::BotPaused));
    let resume = bench.tries(SessionCommand::Resume(home));
    assert_eq!(resume, Err(Refused::BotPaused));
    assert!(bench.stage.is_empty());

    bench.does(BotCommand::Pause { bot, paused: false });
    bench.tell(bot, "Go on");
    assert_eq!(bench.stage.enter().begins(), "Go on");
}

#[test]
fn bots_are_told_apart_by_name_and_need_an_agent_that_can_do_what_they_are_set_to() {
    let bench = Bench::new();
    bench.bot("Ada");
    let create = |change: fn(&mut Bot)| {
        let mut bot = new_bot("Bob");
        change(&mut bot);
        let identity = String::new();
        bench.tries(BotCommand::Create { bot, identity })
    };
    assert_eq!(
        create(|bot| bot.name = " ada".into()),
        Err(Refused::NameTaken)
    );
    assert_eq!(create(|bot| bot.name = " ".into()), Err(Refused::Empty));
    let unknown = Refused::Agent(Obstacle::UnknownAgent("nobody".into()));
    assert_eq!(create(|bot| bot.agent = agent_of("nobody")), Err(unknown));
    let without_terminal = create(|bot| {
        bot.agent = agent_of(OTHER);
        bot.mode = Some(Mode::Terminal);
    });
    assert_eq!(without_terminal, Err(Refused::Agent(Obstacle::NoSuchMode)));
    assert_eq!(create(|_| {}), Ok(()));
}

#[test]
fn an_edited_bot_goes_on_as_someone_new_once_it_is_idle() {
    let bench = Bench::new();
    let mut bot = new_bot("Ada");
    let id = bot.id;
    bench.does(BotCommand::Create {
        bot: bot.clone(),
        identity: String::new(),
    });
    bench.tell(id, "Hello");
    let agent = bench.stage.enter();
    agent.tell(Update::NativeId("conversation-1".into()));
    agent.begins();

    bot.name = "Grace".into();
    bot.agent.selection.model = Some("large".into());
    bench.does(BotCommand::Edit(bot.clone()));
    let Asked::Change(settings) = agent.is_asked() else {
        panic!("the model is changed at once");
    };
    assert_eq!(settings.selection.model.as_deref(), Some("large"));
    a_while();
    assert!(agent.is_left_alone());
    agent.ends(Outcome::Completed);
    agent.leaves();
    let agent = bench.stage.enter();
    assert!(agent.setup.instructions.contains("You are Grace"));
    assert_eq!(agent.setup.resume.as_deref(), Some("conversation-1"));

    // Another agent cannot go on with that conversation.
    bot.agent = agent_of(OTHER);
    bench.does(BotCommand::Edit(bot));
    agent.leaves();
    let agent = bench.stage.enter();
    assert_eq!((agent.agent, &agent.setup.resume), (OTHER, &None));
}

#[test]
fn a_new_identity_takes_effect_once_the_bot_is_idle_and_never_replaces_what_it_was_not_made_from() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    bench.tell(bot, "Hello");
    let agent = bench.stage.enter();
    agent.begins();
    let write = |seen: &str, text: &str| {
        bench.tries(BotCommand::Write {
            space: space(bot),
            file: BotFile::Identity,
            seen: Some(seen.into()),
            text: text.into(),
        })
    };
    write("Never push to main.", "Always ask twice.").unwrap();
    assert_eq!(
        write("Never push to main.", "Never ask."),
        Err(Refused::Changed)
    );
    a_while();
    assert!(agent.is_left_alone());
    agent.ends(Outcome::Completed);
    agent.leaves();
    let instructions = bench.stage.enter().setup.instructions;
    assert!(instructions.contains("Always ask twice."));
    assert!(!instructions.contains("Never push to main."));
}

#[test]
fn what_a_bot_has_noted_can_be_corrected_without_disturbing_it() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    bench.tell(bot, "Hello");
    let agent = bench.stage.enter();
    agent.begins();
    agent.ends(Outcome::Completed);
    let topic = BotFile::Topic("releases".into());
    bench.does(BotCommand::Write {
        space: space(bot),
        file: topic.clone(),
        seen: None,
        text: "On Fridays.".into(),
    });
    let files = bench.engine.files(space(bot)).wait().unwrap();
    let expected = [
        (BotFile::Identity, "Never push to main.".to_owned()),
        (topic, "On Fridays.\n".to_owned()),
    ];
    assert!(files.values().all(|written| written.changed_at.is_some()));
    let texts = files.into_iter().map(|(file, it)| (file, it.text));
    assert_eq!(texts.collect::<Vec<_>>(), expected);
    a_while();
    assert!(agent.is_left_alone());

    let outside = BotCommand::Write {
        space: space(bot),
        file: BotFile::Topic("../IDENTITY".into()),
        seen: None,
        text: "x".into(),
    };
    assert!(matches!(bench.tries(outside), Err(Refused::NotWritten(_))));
}

#[test]
fn a_deleted_bot_takes_its_sessions_along_and_leaves_its_folder() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let folder = bench.engine.space_folder(space(bot)).wait().unwrap();
    bench.tell(bot, "Hello");
    let agent = bench.stage.enter();
    agent.begins();
    bench.does(BotCommand::Delete(bot));
    agent.leaves();
    let left = bench.sees(|workbench| workbench.bots.is_empty());
    assert!(left.sessions.is_empty());
    assert!(folder.read(&BotFile::Identity).unwrap().is_some());
    let words = "Hello?".into();
    let tell = BotCommand::Tell {
        space: space(bot),
        words,
    };
    assert_eq!(bench.tries(tell), Err(Refused::Gone));
}
