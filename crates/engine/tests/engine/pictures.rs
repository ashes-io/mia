//! Pictures of the user's own, and those that they give an agent.

use std::{fs, path::PathBuf};

use mia_domain::*;
use serde_json::json;

use crate::{agent::Actor, bench::*};

pub fn picture(shows: &str) -> Picture {
    Picture::new([b"\x89PNG\r\n\x1a\n", shows.as_bytes()].concat()).unwrap()
}

impl Bench {
    fn keeps(&self, session: SessionId, shows: &str) -> (PictureId, PathBuf) {
        let id = new_id();
        let kept = self.engine.keep_picture(session, id, picture(shows));
        (id, kept.wait().unwrap())
    }

    /// A picture that the user is about to show, while no session has it yet.
    pub fn holds(&self, shows: &str) -> PictureId {
        let id = new_id();
        let picture = picture(shows);
        self.does(Command::KeepPicture { id, picture });
        id
    }

    pub fn finds(&self, session: Option<SessionId>, id: PictureId) -> Option<Picture> {
        let found = self.engine.picture(session, id).wait();
        assert!(matches!(found, Ok(_) | Err(Refused::PictureGone)));
        found.ok()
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
pub fn is_shown(actor: &Actor) -> (String, Vec<PathBuf>) {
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
fn pictures_go_to_the_session_that_hears_of_them() {
    let bench = Bench::new();
    let space = Space::in_project(bench.bot("Ada"), bench.project("work", true));
    let (cat, dog) = (bench.holds("a cat"), bench.holds("a dog"));
    let tell = |pictures| {
        let text = "What is this?".into();
        let words = Words {
            text,
            pictures,
            ..Words::default()
        };
        bench.tries(BotCommand::Tell { space, words })
    };
    // All of them or none.
    assert_eq!(tell(vec![cat, new_id()]), Err(Refused::PictureGone));
    assert_eq!(bench.finds(None, cat), Some(picture("a cat")));

    // Nobody has spoken to the bot there before.
    assert_eq!(tell(vec![cat]), Ok(()));
    let agent = bench.stage.enter();
    let (text, files) = is_shown(&agent);
    assert_eq!(text, "What is this?");
    let shown = files.iter().map(|file| fs::read(file).unwrap());
    let expected = picture("a cat");
    assert_eq!(shown.collect::<Vec<_>>(), [expected.content()]);

    let home = bench.now().home(space).unwrap().id;
    drop(agent);
    let bench = bench.restart();
    assert_eq!(bench.finds(Some(home), cat), Some(expected));
    assert_eq!(bench.finds(None, cat), None);
    // It was never sent.
    assert_eq!(bench.finds(None, dog), None);
}

#[test]
fn a_picture_waits_with_the_words_that_are_not_sent_yet() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    let cat = bench.holds("a cat");
    let draft = json!({"text": "What is", "pictures": [cat]});
    bench.does(Command::Set {
        name: "window".into(),
        value: json!({"drafts": {session.to_string(): draft}}),
    });
    drop(agent);
    let bench = bench.restart();
    // Where it is going to be shown it can be seen already.
    assert_eq!(bench.finds(Some(session), cat), Some(picture("a cat")));
}

#[test]
fn an_answer_can_be_a_picture() {
    let bench = Bench::new();
    let (_, home) = bench.busy_bot("Ada");
    let question = json!({"question": "Which layout?"});
    home.calls("ask_user", question).unwrap();
    let item = bench.sees(|it| !it.items.is_empty()).items[0].id;
    let answer = |pictures| {
        let text = String::new();
        let words = Words {
            text,
            pictures,
            ..Words::default()
        };
        bench.tries(ItemCommand::Answer { item, words })
    };
    assert_eq!(answer(vec![]), Err(Refused::Empty));
    assert_eq!(answer(vec![new_id()]), Err(Refused::PictureGone));
    let state = bench.now().item(item).unwrap().state().clone();
    assert!(matches!(state, ItemState::NeedsYou(_)), "{state:?}");

    let sketch = bench.holds("a sketch");
    assert_eq!(answer(vec![sketch]), Ok(()));
    home.ends(Outcome::Completed);
    let (text, files) = is_shown(&home);
    assert!(text.starts_with("> Which layout?"), "{text}");
    assert_eq!(files.len(), 1);
    let state = bench.now().item(item).unwrap().state().clone();
    assert_eq!(state, ItemState::InProgress);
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

#[test]
fn a_picture_already_kept_with_a_session_can_be_kept_again_and_is_not_replaced() {
    let bench = Bench::new();
    let (session, _agent) = bench.session();
    let (sketch, file) = bench.keeps(session, "a sketch");

    let again = bench
        .engine
        .keep_picture(session, sketch, picture("a sketch"))
        .wait();
    assert_eq!(again, Ok(file));

    let another = bench
        .engine
        .keep_picture(session, sketch, picture("a bird"))
        .wait();
    assert!(
        matches!(another, Err(Refused::NotWritten(_))),
        "{another:?}"
    );
    assert_eq!(
        bench.engine.picture(Some(session), sketch).wait(),
        Ok(picture("a sketch"))
    );
}
