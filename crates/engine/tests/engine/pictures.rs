//! Pictures of the user's own, and those that they give an agent.

use std::{fs, path::PathBuf};

use mia_domain::*;
use serde_json::json;

use crate::{agent::Actor, bench::*};

fn picture(shows: &str) -> Picture {
    Picture::new([b"\x89PNG\r\n\x1a\n", shows.as_bytes()].concat()).unwrap()
}

impl Bench {
    fn keeps(&self, session: SessionId, shows: &str) -> (PictureId, PathBuf) {
        let id = new_id();
        let kept = self.engine.keep_picture(session, id, picture(shows));
        (id, kept.wait().unwrap())
    }
}

fn say(session: SessionId, text: &str, pictures: Vec<PictureId>) -> SessionCommand {
    let text = text.into();
    SessionCommand::Say {
        session,
        words: Words {
            text,
            pictures,
            ..Words::default()
        },
        steer: false,
    }
}

/// Begins with what it is sent, and returns its text and pictures.
fn is_shown(actor: &Actor) -> (String, Vec<PathBuf>) {
    let input = actor.is_sent();
    actor.takes(&input);
    (input.text, input.pictures)
}

#[test]
fn a_picture_goes_to_the_agent_with_the_words_and_stays_with_the_session() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let (cat, cat_file) = bench.keeps(session, "a cat");
    let (dog, dog_file) = bench.keeps(session, "a dog");
    bench.does(say(session, "Which one?", vec![cat, dog]));
    let expected = ("Which one?".into(), vec![cat_file.clone(), dog_file]);
    assert_eq!(is_shown(&agent), expected);
    bench.does(say(session, "", vec![cat]));
    agent.ends(Outcome::Completed);
    assert_eq!(is_shown(&agent), (String::new(), vec![cat_file.clone()]));

    let said = |text: &str, pictures| {
        Entry::User(Words {
            text: text.into(),
            pictures,
            ..Words::default()
        })
    };
    let transcript = bench.reads(session, |entries| entries.len() == 3);
    assert_eq!(transcript[0], said("Which one?", vec![cat, dog]));
    assert_eq!(transcript[2], said("", vec![cat]));
    let shown = bench.engine.picture(Some(session), cat).wait();
    assert_eq!(shown, Ok(picture("a cat")));

    bench.does(SessionCommand::Delete(session));
    agent.leaves();
    wait_until(|| !cat_file.exists());
    let gone = bench.engine.picture(Some(session), cat).wait();
    assert_eq!(gone, Err(Refused::PictureGone));
}

#[test]
fn an_agent_that_takes_no_pictures_is_told_where_they_are() {
    let bench = Bench::new();
    let (session, chat) = bench.session();
    bench.say(session, "Hello");
    chat.does();
    bench.sees_state(session, &SessionState::Idle(Some(Outcome::Completed)));
    bench.does(SessionCommand::SwitchMode {
        session,
        mode: Mode::Terminal,
    });
    chat.leaves();
    let agent = bench.stage.enter();
    let (cat, file) = bench.keeps(session, "a cat");
    bench.does(say(session, "What is this?", vec![cat]));
    let words = format!("What is this?\n{}", file.display());
    assert_eq!(is_shown(&agent), (words, Vec::new()));
}

#[test]
fn a_picture_that_is_gone_is_not_spoken_of() {
    let bench = Bench::new();
    let (session, _agent) = bench.session();
    let (cat, file) = bench.keeps(session, "a cat");
    fs::remove_file(file).unwrap();
    let refused = bench.tries(say(session, "What is this?", vec![cat]));
    assert_eq!(refused, Err(Refused::PictureGone));
    assert_eq!(bench.tries(say(session, " ", vec![])), Err(Refused::Empty));

    let nowhere = bench
        .engine
        .keep_picture(new_id(), new_id(), picture("a cat"));
    assert_eq!(nowhere.wait(), Err(Refused::Gone));
}

#[test]
fn the_picture_that_the_user_has_is_there_when_mia_starts_again() {
    let bench = Bench::new();
    let (chosen, tried) = (new_id(), new_id());
    for (id, shows) in [(chosen, "a cat"), (tried, "a dog")] {
        let picture = picture(shows);
        bench.does(Command::KeepPicture { id, picture });
        assert!(bench.has_written(shows));
    }
    bench.does(Command::Set {
        name: UserSettings::NAME.into(),
        value: json!({"name": "Lin", "picture": chosen}),
    });
    let bench = bench.restart();
    assert!(bench.has_written("a cat"));
    assert!(!bench.has_written("a dog"));

    let another = Command::KeepPicture {
        id: chosen,
        picture: picture("a bird"),
    };
    assert!(matches!(bench.tries(another), Err(Refused::NotWritten(_))));
}

#[test]
fn a_bot_can_have_a_picture_that_mia_keeps_and_no_other() {
    let bench = Bench::new();
    let id = bench.bot("Ada");
    let with = |bench: &Bench, picture| {
        let mut bot = bench.now().bot(id).unwrap().clone();
        let tones = bot.portrait.tones();
        bot.portrait = Portrait::Own { picture, tones };
        bot
    };
    let picked = new_id();
    let unknown = BotCommand::Edit(with(&bench, picked));
    assert_eq!(bench.tries(unknown), Err(Refused::PictureGone));

    let picture = picture("Ada");
    bench.does(Command::KeepPicture {
        id: picked,
        picture,
    });
    bench.does(BotCommand::Edit(with(&bench, picked)));
    let bench = bench.restart();
    assert!(bench.has_written("Ada"));
}
