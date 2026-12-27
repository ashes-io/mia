//! What bots and workers say to each other, and what the user can do about it.

use std::sync::Arc;

use jiff::Timestamp;
use mia_agents::OpenError;
use mia_domain::*;
use serde_json::json;

use crate::{agent::*, bench::*};

#[test]
fn a_question_wakes_another_bot_and_the_answer_comes_back() {
    let bench = Bench::new();
    let Exchange { ada, grace, id, .. } = asked(&bench);
    let more = grace.calls("read_sender", json!({"message": id.0}));
    let more = more.unwrap();
    assert!(
        more.contains("`Ada`") && more.contains("The user: Begin"),
        "{more}"
    );
    let unknown = ada.calls("read_sender", json!({"message": id.0}));
    assert!(unknown.unwrap_err().contains("no message with the id"));
    let answer = json!({"message": id.0, "text": "Yes, it is."});
    let told = grace.calls("reply", answer.clone()).unwrap();
    assert!(told.contains("`Ada`"), "{told}");
    let again = grace.calls("reply", answer).unwrap_err();
    assert!(again.contains("already"), "{again}");
    grace.ends(Outcome::Completed);

    let mail = ada.begins();
    let kind = format!("from=\"Grace\" kind=\"reply\" to=\"{}\"", id.0);
    assert!(
        mail.contains(&kind) && mail.contains("Yes, it is."),
        "{mail}"
    );
    let workbench = bench.now();
    assert!(workbench.open_questions().is_empty());
    let [conversation] = &workbench.conversations()[..] else {
        panic!("{:#?}", workbench.conversations());
    };
    let said = conversation.said.iter().map(|said| match said {
        Said::Word(word) => word.words.text.as_str(),
        Said::Message(message) => &message.text,
    });
    let said: Vec<_> = said.collect();
    assert_eq!(said, ["Begin", "Is the parser yours?", "Yes, it is."]);
}

#[test]
fn whoever_reads_the_sender_of_a_message_sees_only_what_belongs_to_it() {
    let bench = Bench::new();
    let (bot, ada) = bench.busy_bot("Ada");
    bench.bot("Grace");
    ada.says("That stays between us.");
    ada.ends(Outcome::Completed);
    bench.tell(bot, "Ask Grace whose the parser is");
    ada.begins();
    ada.says("I am asking.");
    let id = asks(&ada, "Grace", "Is the parser yours?");
    ada.ends(Outcome::Completed);
    let grace = bench.stage.enter();
    grace.begins();
    let read = || {
        let sender = json!({"message": id.0});
        grace.calls("read_sender", sender).unwrap()
    };
    // However much has happened since.
    bench.tell(bot, "And now something else");
    ada.begins();
    for _ in 0..100 {
        ada.says("Something else.");
    }
    ada.ends(Outcome::Completed);
    let last = [text("Something else."), ended(Outcome::Completed)];
    bench.reads(bench.home(bot), |entries| entries.ends_with(&last));
    let sender = read();
    let has_told = |text: &str| sender.contains(text);
    assert!(has_told("The user: Ask Grace") && has_told("I am asking."));
    assert!(!has_told("Begin") && !has_told("between us") && !has_told("omething else"));

    let answer = json!({"message": id.0, "text": "Yes, it is."});
    grace.calls("reply", answer).unwrap();
    ada.begins();
    ada.says("So it is Grace's.");
    ada.ends(Outcome::Completed);
    let last = [text("So it is Grace's."), ended(Outcome::Completed)];
    bench.reads(bench.home(bot), |entries| entries.ends_with(&last));
    let sender = read();
    assert!(sender.contains("I am asking.") && sender.contains("So it is Grace's."));
    assert!(!sender.contains("omething else"), "{sender}");
}

#[test]
fn a_note_wakes_nobody_and_is_read_with_the_next_turn() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    bench.bot("Grace");
    let note = json!({"to": "Grace", "kind": "note", "text": "The build is green."});
    ada.calls("send_message", note).unwrap();
    a_while();
    assert!(bench.stage.is_empty());
    asks(&ada, "Grace", "Is the parser yours?");
    let mail = bench.stage.enter().begins();
    let note = mail.find("The build is green.").expect("the note is there");
    assert!(note < mail.find("Is the parser yours?").unwrap(), "{mail}");
}

#[test]
fn a_question_waits_until_its_receiver_can_read_it() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    let (bot, grace) = bench.busy_bot("Grace");
    grace.tell(Update::Signal(Signal::Asking(Dialog::Approval)));
    asks(&ada, "Grace", "One?");
    a_while();
    grace.tell(Update::Signal(Signal::Working));
    a_while();
    assert!(grace.is_left_alone());
    grace.ends(Outcome::Completed);
    assert!(grace.begins().contains("One?"));
    grace.ends(Outcome::Completed);

    // One that does not run is started for it.
    let home = bench.home(bot);
    bench.does(SessionCommand::Stop(home));
    grace.leaves();
    asks(&ada, "Grace", "Two?");
    assert!(bench.stage.enter().begins().contains("Two?"));
}

#[test]
fn a_worker_asks_its_bot_and_goes_on_with_the_answer() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    ada.ends(Outcome::Completed);
    let question = json!({"kind": "question", "text": "Which one?"});
    worker.calls("message_bot", question).unwrap();
    worker.ends(Outcome::Completed);
    let mail = ada.begins();
    assert!(
        mail.contains("from=\"Fix the parser\" kind=\"question\""),
        "{mail}"
    );
    // It is not asked for its report while it waits.
    a_while();
    assert!(worker.is_left_alone());
    let answer = json!({"message": last(&bench).id.0, "text": "The old one."});
    ada.calls("reply", answer).unwrap();
    assert!(worker.begins().contains("The old one."));
}

#[test]
fn whoever_forgets_to_answer_is_reminded_once() {
    let bench = Bench::new();
    let Exchange { ada, grace, id, .. } = asked(&bench);
    grace.says("Yes, the parser is mine.");
    grace.ends(Outcome::Completed);
    let reminder = grace.begins();
    let question = format!("id {}", id.0);
    assert!(
        reminder.contains("`reply`") && reminder.contains(&question),
        "{reminder}"
    );
    grace.ends(Outcome::Completed);
    a_while();
    assert!(grace.is_left_alone() && ada.is_left_alone());
    assert_eq!(bench.now().open_questions().len(), 1);
}

#[test]
fn whoever_needs_something_before_it_can_answer_is_reminded_only_afterwards() {
    type Need = fn(&Bench, &Exchange);
    let needs: [Need; 3] = [
        |bench, Exchange { grace, .. }| {
            let question = json!({"question": "Which parser?"});
            grace.calls("ask_user", question).unwrap();
            grace.ends(Outcome::Completed);
            a_while();
            assert!(grace.is_left_alone());
            let item = bench.now().items[0].id;
            let words = "The old one".into();
            bench.does(ItemCommand::Answer { item, words });
        },
        |bench, Exchange { ada, grace, .. }| {
            asks(grace, "Ada", "Which parser?");
            grace.ends(Outcome::Completed);
            ada.begins();
            let answer = json!({"message": last(bench).id.0, "text": "The old one."});
            a_while();
            assert!(grace.is_left_alone());
            ada.calls("reply", answer).unwrap();
        },
        |bench, Exchange { grace, .. }| {
            bench.repository("decoder");
            let job = json!({"project": "decoder", "task": "Find the parser"});
            grace.calls("start_worker", job).unwrap();
            grace.ends(Outcome::Completed);
            let worker = bench.stage.enter();
            worker.begins();
            a_while();
            assert!(grace.is_left_alone());
            let report = json!({"succeeded": true, "text": "There is one."});
            worker.calls("report", report).unwrap();
        },
    ];
    for need in needs {
        let bench = Bench::new();
        let exchange = asked(&bench);
        need(&bench, &exchange);
        let Exchange { grace, id, .. } = exchange;
        assert!(!grace.begins().contains("`reply`"));
        grace.ends(Outcome::Completed);
        assert!(grace.begins().contains("`reply`"));
        // Whatever it does now is for the question again.
        asks(&grace, "Ada", "Are you sure?");
        assert_eq!(last(&bench).chain, message(&bench, id).chain);
    }
}

#[test]
fn what_went_on_before_a_question_is_no_reason_not_to_answer_it() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    ada.calls("ask_user", json!({"question": "Which parser?"}))
        .unwrap();
    let (_, grace) = bench.busy_bot("Grace");
    asks(&grace, "Ada", "How is it going?");
    ada.ends(Outcome::Completed);
    assert!(ada.begins().contains("How is it going?"));
    ada.ends(Outcome::Completed);
    assert!(ada.begins().contains("`reply`"));
    drop(worker);
}

#[test]
fn a_reminder_does_not_disturb_what_the_user_types_on_the_terminal() {
    let bench = Bench::new();
    on_terminals(&bench);
    let Exchange { grace, bot, .. } = asked(&bench);
    bench.terminal(bench.home(bot)).type_text("Wait, I am just");
    grace.ends(Outcome::Completed);
    a_while();
    assert!(grace.is_left_alone());
}

#[test]
fn a_worker_is_reminded_of_a_question_before_it_leaves_or_is_asked_for_its_report() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    worker.ends(Outcome::Completed);
    assert!(worker.begins().contains("`report`"));
    asks(&ada, "Fix the parser", "Did you test it?");
    worker.ends(Outcome::Completed);
    assert!(worker.begins().contains("Did you test it?"));
    worker.ends(Outcome::Completed);
    assert!(worker.begins().contains("`reply`"));
    worker.ends(Outcome::Completed);
    assert!(worker.begins().contains("`report`"));
    let report = json!({"succeeded": true, "text": "Done, and tested."});
    worker.calls("report", report).unwrap();
    worker.ends(Outcome::Completed);
    worker.leaves();

    asks(&ada, "Fix the parser", "On which system?");
    let worker = bench.stage.enter();
    assert!(worker.begins().contains("On which system?"));
    worker.ends(Outcome::Completed);
    assert!(worker.begins().contains("`reply`"));
    worker.ends(Outcome::Completed);
    worker.leaves();
}

#[test]
fn a_question_within_a_paused_bot_waits_with_it() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    let question = json!({"kind": "question", "text": "The old or the new one?"});
    worker.calls("message_bot", question).unwrap();
    let bot = bench.now().bots[0].id;
    bench.does(BotCommand::Pause { bot, paused: true });
    ada.leaves();
    worker.leaves();
    a_while();
    assert_eq!(bench.now().open_questions().len(), 1);
}

#[test]
fn a_worker_whose_job_is_over_answers_a_question_and_leaves_again() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    let report = json!({"succeeded": true, "text": "Done."});
    worker.calls("report", report).unwrap();
    worker.ends(Outcome::Completed);
    worker.leaves();
    let stopped = SessionState::Stopped { interrupted: false };
    bench.sees_state(bench.worker("Fix the parser"), &stopped);

    let note = json!({"to": "Fix the parser", "kind": "note", "text": "Thanks."});
    let refused = ada.calls("send_message", note).unwrap_err();
    assert!(refused.contains("is over"), "{refused}");
    asks(&ada, "fix the parser", "Did you test it?");
    let worker = bench.stage.enter();
    worker.begins();
    let answer = json!({"message": last(&bench).id.0, "text": "I did."});
    worker.calls("reply", answer).unwrap();
    worker.ends(Outcome::Completed);
    worker.leaves();
    ada.ends(Outcome::Completed);
    assert!(ada.begins().contains("I did."));
}

#[test]
fn an_item_that_is_handed_over_is_the_job_of_the_other_bot() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    let grace = bench.bot("Grace");
    let item = json!({"title": "Ship 2.0", "done_means": "It is on the server."});
    ada.calls("create_item", item).unwrap();
    let hand_over = || {
        let job = json!({"item": 1, "to": "Grace", "text": "The build is ready."});
        ada.calls("hand_over", job)
    };
    let job = json!({"project": "decoder", "task": "Build it", "item": 1});
    ada.calls("start_worker", job).unwrap();
    let builder = bench.stage.enter();
    let refused = hand_over().unwrap_err();
    assert!(refused.contains("has not reported yet"), "{refused}");
    ada.calls("stop_worker", json!({"worker": "Build it"}))
        .unwrap();
    builder.leaves();

    hand_over().unwrap();
    let mail = bench.stage.enter().begins();
    let kind = "from=\"Ada\" kind=\"handoff\" item=\"#1\"";
    assert!(
        mail.contains(kind) && mail.contains("The build is ready."),
        "{mail}"
    );
    assert_eq!(bench.now().items[0].owner, space(grace));
    assert!(hand_over().unwrap_err().contains("You have no item #1"));
    drop(worker);
}

#[test]
fn a_message_that_cannot_be_sent_says_why() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    let bot = bench.bot("Grace");
    let send = |to: &str, text: &str| {
        let question = json!({"to": to, "kind": "question", "text": text});
        ada.calls("send_message", question).unwrap_err()
    };
    assert!(send("Linus", "Hello?").contains("nobody called `Linus`"));
    assert!(send("Ada", "Hello?").contains("nobody called `Ada`"));
    assert!(send("Grace", &"x".repeat(512 * 1024 + 1)).contains("longer than 524288 bytes"));
    let reply = json!({"message": 99, "text": "Yes."});
    let refused = ada.calls("reply", reply).unwrap_err();
    assert!(refused.contains("nobody has asked you a question with the id 99"));
    bench.does(BotCommand::Pause { bot, paused: true });
    assert!(send("Grace", "Hello?").contains("has paused `Grace`"));
    assert!(bench.now().messages.is_empty());
    bench.does(BotCommand::Pause { bot, paused: false });
    asks(&ada, "Grace", "Hello?");
    assert!(send("Grace", "Hello?").contains("a moment ago"));
}

#[test]
fn whoever_asked_a_bot_whose_turn_fails_hears_that_and_a_later_answer_too() {
    let bench = Bench::new();
    let Exchange {
        ada,
        grace,
        id,
        bot,
    } = asked(&bench);
    grace.ends(failed());
    let mail = ada.does();
    let kind = format!("kind=\"reply\" to=\"{}\" automatic=\"true\"", id.0);
    assert!(mail.contains(&kind) && mail.contains("500"), "{mail}");
    a_while();
    assert!(ada.is_left_alone());

    bench.tell(bot, "Try again");
    grace.begins();
    let answer = json!({"message": id.0, "text": "Yes, it is."});
    grace.calls("reply", answer).unwrap();
    assert!(ada.begins().contains("Yes, it is."));
}

#[test]
fn every_way_not_to_answer_is_told_to_the_one_who_asked() {
    type Deed = fn(&Bench, BotId, Actor);
    let ways: [(&str, Deed); 4] = [
        ("the user has paused Grace", |bench, bot, grace| {
            bench.does(BotCommand::Pause { bot, paused: true });
            grace.leaves();
        }),
        ("deleted", |bench, bot, grace| {
            bench.does(BotCommand::Delete(bot));
            grace.leaves();
        }),
        ("stopped in the middle of its turn", |bench, bot, grace| {
            bench.does(SessionCommand::Stop(bench.home(bot)));
            grace.leaves();
        }),
        ("stopped in the middle of its turn", |_, _, grace| {
            grace.crashes(Crash::default());
        }),
    ];
    for (why, deed) in ways {
        let bench = Bench::new();
        let Exchange {
            ada, grace, bot, ..
        } = asked(&bench);
        deed(&bench, bot, grace);
        let mail = ada.begins();
        assert!(mail.contains("automatic=\"true\""), "{mail}");
        assert!(mail.contains(why), "{why}: {mail}");
        assert!(bench.now().open_questions().is_empty());
    }
}

#[test]
fn a_question_that_mia_has_answered_is_not_left_for_the_user_to_send_again() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    let bot = bench.bot("Grace");
    let id = asks(&ada, "Grace", "Is the parser yours?");
    let grace = bench.stage.enter();
    // It is given the question and has not begun with it when it has to go.
    grace.is_sent();
    bench.does(BotCommand::Pause { bot, paused: true });
    grace.leaves();
    ada.ends(Outcome::Completed);
    assert!(ada.begins().contains("the user has paused Grace"));
    assert_eq!(delivery(&bench, id), Delivery::Canceled);
    let needs = bench.now().overview(None, Timestamp::now()).needs_you.len();
    assert_eq!(needs, 0);
}

#[test]
fn a_question_to_a_bot_that_cannot_start_is_answered_and_not_kept() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    let bot = bench.bot("Grace");
    bench
        .stage
        .fail_next(OpenError::Refused("Not signed in".into()));
    let asked = asks(&ada, "Grace", "Is the parser yours?");
    ada.ends(Outcome::Completed);
    assert!(ada.begins().contains("Not signed in"));
    assert_eq!(delivery(&bench, asked), Delivery::Canceled);
    bench.tell(bot, "Hello");
    assert_eq!(bench.stage.enter().does(), "Hello");
}

#[test]
fn a_question_that_stays_open_for_too_long_is_answered() {
    let bench = Bench::new();
    let Exchange { ada, grace, .. } = asked(&bench);
    limits(&bench, json!({"reply_within": "PT0.5S"}));
    // Its turn goes on, and nothing else happens.
    assert!(ada.begins().contains("none has come within"));
    drop(grace);
}

/// Ada and Grace ask each other a new question in every turn, until one of them has to wait.
/// Returns how many questions there are then.
fn talk<'a>(
    mut speaker: (&'a Actor, &'a str),
    mut listener: (&'a Actor, &'a str),
    mut count: usize,
) -> usize {
    loop {
        speaker.0.begins();
        count += 1;
        let told = say(speaker.0, listener.1, &format!("Question {count}?"));
        speaker.0.ends(Outcome::Completed);
        if told.unwrap().contains("For now it waits") {
            return count;
        }
        (speaker, listener) = (listener, speaker);
    }
}

#[test]
fn two_bots_that_would_talk_forever_wait_for_the_user_at_the_limit() {
    let bench = Bench::new();
    limits(&bench, json!({"hops": 4}));
    let Exchange {
        ada,
        grace,
        id,
        bot,
    } = asked(&bench);
    let told = say(&grace, "Ada", "Question 2?").unwrap();
    assert!(!told.contains("For now it waits"));
    grace.ends(Outcome::Completed);
    let count = talk((&ada, "Ada"), (&grace, "Grace"), 2);
    assert_eq!(count, 6);
    a_while();
    assert!(ada.is_left_alone() && grace.is_left_alone());

    let chain = bench.now().chains[0].id;
    let asks_the_user = |bench: &Bench, who: Option<BotId>| {
        let workbench = bench.now();
        let needs = workbench.overview(who, Timestamp::now()).needs_you;
        matches!(&needs[..], [Need::Chain { chain: it, limit: Limit::Hops }] if it.id == chain)
    };
    assert!(asks_the_user(&bench, None) && asks_the_user(&bench, Some(bot)));

    // The one that waits is read, and then they have as many more.
    bench.does(ChainCommand::Continue(chain));
    let count = talk((&ada, "Ada"), (&grace, "Grace"), count);
    assert_eq!(count, 11);
    assert!(asks_the_user(&bench, None));

    bench.does(ChainCommand::Stop(chain));
    a_while();
    assert!(ada.is_left_alone() && grace.is_left_alone());
    let workbench = bench.now();
    let overview = workbench.overview(None, Timestamp::now());
    assert!(overview.needs_you.is_empty());
    assert!(workbench.open_questions().is_empty());
    assert_eq!(delivery(&bench, id), Delivery::Delivered);
}

#[test]
fn stopping_a_chain_ends_all_that_goes_on_in_it_and_wakes_nobody() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    bench.bot("Grace");
    bench.bot("Linus");
    asks(&ada, "Grace", "Is the parser yours?");
    let grace = bench.stage.enter();
    grace.begins();
    asks(&ada, "Linus", "Or yours?");
    let linus = bench.stage.enter();
    let sent = linus.is_sent();

    bench.does(ChainCommand::Stop(bench.now().chains[0].id));
    worker.leaves();
    assert_eq!(grace.is_asked(), Asked::Interrupt);
    grace.ends(Outcome::Interrupted);
    // It had not begun with what it was given, so it is stopped as soon as it does.
    linus.takes(&sent);
    assert_eq!(linus.is_asked(), Asked::Interrupt);
    linus.ends(Outcome::Interrupted);
    let refused = say(&ada, "Grace", "Are you still there?").unwrap_err();
    assert!(refused.contains("the user has stopped this"), "{refused}");
    let job = json!({"project": "decoder", "task": "Two"});
    let refused = ada.calls("start_worker", job).unwrap_err();
    assert!(refused.contains("the user has stopped this"), "{refused}");
    a_while();
    assert!(grace.is_left_alone() && linus.is_left_alone() && bench.stage.is_empty());
    let workbench = bench.now();
    let worker = workbench.session(bench.worker("Fix the parser")).unwrap();
    let stopped = Verdict::Missing(NoReport::StoppedByUser);
    assert_eq!(worker.verdict, Some(stopped));
    assert_eq!(ada.is_asked(), Asked::Interrupt);
    ada.ends(Outcome::Interrupted);
    // With the user's next word something new begins.
    bench.tell(workbench.bots[0].id, "Begin anew");
    ada.begins();
    asks(&ada, "Grace", "Are you still there?");
    assert!(grace.begins().contains("Are you still there?"));
}

#[test]
fn what_the_user_writes_into_a_chain_belongs_to_it_and_lets_it_go_on() {
    let bench = Bench::new();
    limits(&bench, json!({"turns": 0}));
    let (_, ada) = bench.busy_bot("Ada");
    let to = bench.bot("Grace");
    let question = asks(&ada, "Grace", "Is the parser yours?");
    ada.ends(Outcome::Completed);
    let workbench = comes_to(&bench, Limit::Turns);
    limits(&bench, json!({}));
    let chain = workbench.chains[0].id;
    let say = |chain, words| {
        let to = Party::Bot(space(to));
        bench.tries(ChainCommand::Say { chain, to, words })
    };
    assert_eq!(say(chain, " ".into()), Err(Refused::Empty));
    assert_eq!(say(new_id(), "Hello".into()), Err(Refused::Gone));
    let to_a_stranger = bench.tries(ChainCommand::Say {
        chain,
        to: Party::Bot(space(bench.bot("Linus"))),
        words: "Hello".into(),
    });
    assert_eq!(to_a_stranger, Err(Refused::Gone));
    let urgent = Words {
        text: "It is urgent".into(),
        pictures: vec![bench.holds("a sketch")],
        ..Words::default()
    };
    say(chain, urgent.clone()).unwrap();
    let grace = bench.stage.enter();
    // The user goes before everyone else.
    let input = grace.is_sent();
    assert_eq!((&input.text, input.pictures.len()), (&urgent.text, 1));
    grace.takes(&input);
    asks(&grace, "Ada", "What is?");
    assert_eq!(last(&bench).chain, chain);
    grace.ends(Outcome::Completed);
    assert!(grace.begins().contains("Is the parser yours?"));
    let answer = json!({"message": question.0, "text": "Yes, it is."});
    grace.calls("reply", answer).unwrap();
    grace.ends(Outcome::Completed);
    ada.begins();
    let workbench = bench.now();
    let words = workbench.chains[0].words.iter().map(|word| &word.words);
    assert_eq!(words.collect::<Vec<_>>(), [&"Begin".into(), &urgent]);
    assert!(workbench.messages.iter().all(|it| it.chain == chain));
    assert_eq!(workbench.conversations()[0].said.len(), 5);
}

#[test]
fn a_chain_at_its_limit_goes_on_when_the_user_speaks_to_one_of_its_bots() {
    let bench = Bench::new();
    limits(&bench, json!({"turns": 0}));
    let (bot, ada) = bench.busy_bot("Ada");
    bench.bot("Grace");
    asks(&ada, "Grace", "Is the parser yours?");
    ada.ends(Outcome::Completed);
    comes_to(&bench, Limit::Turns);
    limits(&bench, json!({}));
    bench.tell(bot, "Go on");
    assert_eq!(ada.begins(), "Go on");
    let grace = bench.stage.enter();
    assert!(grace.begins().contains("Is the parser yours?"));
}

#[test]
fn a_chain_goes_on_or_stops_although_its_bots_follow_others_by_now() {
    for goes_on in [true, false] {
        let bench = Bench::new();
        limits(&bench, json!({"turns": 0}));
        let (_, ada) = bench.busy_bot("Ada");
        bench.bot("Grace");
        let question = asks(&ada, "Grace", "Is the parser yours?");
        ada.ends(Outcome::Completed);
        let chain = comes_to(&bench, Limit::Turns).chains[0].id;
        limits(&bench, json!({}));
        let grace = bench.stage.enter();
        let (_, linus) = bench.busy_bot("Linus");
        asks(&linus, "Ada", "Are you there?");
        assert!(ada.begins().contains("Are you there?"));

        if goes_on {
            bench.does(ChainCommand::Continue(chain));
            assert!(grace.begins().contains("Is the parser yours?"));
        } else {
            bench.does(ChainCommand::Stop(chain));
            assert_eq!(delivery(&bench, question), Delivery::Canceled);
            a_while();
            assert!(grace.is_left_alone() && ada.is_left_alone());
        }
    }
}

#[test]
fn an_answer_does_not_draw_into_its_chain_what_the_user_wants_besides() {
    let bench = Bench::new();
    let Exchange {
        ada,
        grace,
        id,
        bot,
    } = asked(&bench);
    grace.ends(Outcome::Completed);
    // It is reminded, and does not answer.
    grace.does();
    bench.bot("Linus");
    bench.tell(bot, "Tell Ada yes, and ask Linus for the plan");
    grace.begins();
    let answer = json!({"message": id.0, "text": "Yes."});
    grace.calls("reply", answer).unwrap();
    asks(&grace, "Linus", "Where is the plan?");
    let workbench = bench.now();
    let chains: Vec<_> = workbench.chains.iter().collect();
    let [first, second] = chains[..] else {
        panic!("{chains:#?}");
    };
    let chain_of = workbench.messages.iter().map(|message| message.chain);
    assert_eq!(
        chain_of.collect::<Vec<_>>(),
        [first.id, first.id, second.id]
    );
    let word = "Tell Ada yes, and ask Linus for the plan";
    assert_eq!(second.words[0].words.text, word);
    drop(ada);
}

#[test]
fn a_chain_at_its_limit_does_not_hold_back_the_mail_of_others() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    let (_, linus) = bench.busy_bot("Linus");
    let (_, grace) = bench.busy_bot("Grace");
    asks(&linus, "Grace", "One?");
    asks(&ada, "Grace", "Two?");
    limits(&bench, json!({"turns": 0}));
    grace.ends(Outcome::Completed);
    bench.sees(|it| it.chains.iter().all(|chain| chain.paused().is_some()));
    let chain = bench.now().chains[0].id;
    limits(&bench, json!({}));
    bench.does(ChainCommand::Continue(chain));
    let mail = grace.begins();
    assert!(mail.contains("One?") && !mail.contains("Two?"), "{mail}");
}

#[test]
fn a_bot_that_has_used_up_its_tokens_for_the_day_waits_for_the_user() {
    let bench = Bench::new();
    limits(&bench, json!({"tokens_per_day": 100}));
    let (_, ada) = bench.busy_bot("Ada");
    bench.bot("Grace");
    let question = asks(&ada, "Grace", "Is the parser yours?");
    ada.tell(Update::Entry(Entry::Ended {
        outcome: Outcome::Completed,
        usage: Some(Usage {
            input: 90,
            cached: 5000,
            output: 10,
        }),
    }));
    ada.tell(Update::Signal(Signal::Ended(Outcome::Completed)));
    // The limit of one bot is not that of another.
    let grace = bench.stage.enter();
    grace.begins();
    let answer = json!({"message": question.0, "text": "Yes, it is."});
    grace.calls("reply", answer).unwrap();
    let workbench = comes_to(&bench, Limit::Tokens);
    a_while();
    assert!(ada.is_left_alone());
    bench.does(ChainCommand::Continue(workbench.chains[0].id));
    assert!(ada.begins().contains("Yes, it is."));
}

#[test]
fn a_message_that_was_stored_but_not_delivered_is_delivered_after_a_power_cut() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    bench.bot("Grace");
    let door = bench.stage.close();
    let id = asks(&ada, "Grace", "Is the parser yours?");
    let after = bench.after_power_cut();
    let grace = after.stage.enter();
    let mail = grace.begins();
    assert_eq!(mail.matches("Is the parser yours?").count(), 1);
    let answer = json!({"message": id.0, "text": "Yes, it is."});
    grace.calls("reply", answer).unwrap();
    grace.ends(Outcome::Completed);
    a_while();
    assert!(grace.is_left_alone());
    assert_eq!(delivery(&after, id), Delivery::Delivered);
    drop(door);
}

#[test]
fn a_message_that_may_have_arrived_before_a_power_cut_is_sent_again_only_by_the_user() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    let bot = bench.bot("Grace");
    let id = asks(&ada, "Grace", "Delete the old branch, will you?");
    let grace = bench.stage.enter();
    grace.is_sent();

    let after = bench.after_power_cut();
    a_while();
    assert!(after.stage.is_empty());
    let workbench = after.now();
    let needs = workbench.overview(Some(bot), Timestamp::now()).needs_you;
    let [Need::Unconfirmed { messages, .. }] = &needs[..] else {
        panic!("{needs:#?}");
    };
    assert_eq!(messages[0].id, id);
    after.does(MessageCommand::SendAgain(vec![id]));
    let grace = after.stage.enter();
    assert!(grace.does().contains("Delete the old branch"));
    let again = after.tries(MessageCommand::SendAgain(vec![id]));
    assert_eq!(again, Err(Refused::Delivered));
    let workbench = after.now();
    let overview = workbench.overview(None, Timestamp::now());
    assert!(overview.needs_you.is_empty());

    // Whoever asked hears of it if the user would rather not.
    let after = bench.after_power_cut();
    after.does(MessageCommand::TakeBack(vec![id]));
    let mail = after.stage.enter().begins();
    assert!(mail.contains("took the question back"), "{mail}");
}

#[test]
fn a_job_that_the_user_takes_back_is_over_before_it_begins() {
    let bench = Bench::new();
    bench.repository("decoder");
    limits(&bench, json!({"sessions": 1}));
    let (_, ada) = bench.busy_bot("Ada");
    let job = json!({"project": "decoder", "task": "Fix the parser"});
    ada.calls("start_worker", job).unwrap();
    bench.does(MessageCommand::TakeBack(vec![last(&bench).id]));
    let verdict = bench.sees_verdict(bench.worker("Fix the parser"));
    assert_eq!(verdict, Verdict::Missing(NoReport::StoppedByUser));
    ada.ends(Outcome::Completed);
    assert!(ada.begins().contains("took the job back"));
    a_while();
    assert!(bench.stage.is_empty());
}

#[test]
fn an_item_comes_back_when_nobody_reads_its_handoff() {
    for by_deleting in [false, true] {
        let bench = Bench::new();
        let (bot, ada) = bench.busy_bot("Ada");
        let item = json!({"title": "Ship 2.0", "done_means": "It is on the server."});
        ada.calls("create_item", item).unwrap();
        let (other, grace) = bench.busy_bot("Grace");
        let job = json!({"item": 1, "to": "Grace", "text": "The build is ready."});
        ada.calls("hand_over", job).unwrap();
        assert_eq!(bench.now().items[0].owner, space(other));
        if by_deleting {
            bench.does(BotCommand::Delete(other));
            grace.leaves();
        } else {
            bench.does(MessageCommand::TakeBack(vec![last(&bench).id]));
        }
        let item = bench.now().items[0].clone();
        assert_eq!((item.owner, item.is_closed()), (space(bot), false));
    }
}

#[test]
fn workers_that_a_restart_has_cut_off_go_on_together() {
    let bench = Bench::new();
    let (ada, one) = bench.bot_with_worker("One");
    let job = json!({"project": "decoder", "task": "Two"});
    ada.calls("start_worker", job).unwrap();
    let two = bench.stage.enter();
    two.begins();
    for (worker, name) in [(&one, "One"), (&two, "Two")] {
        worker.tell(Update::NativeId(name.into()));
        let id = bench.worker(name);
        bench.sees(|it| it.session(id).unwrap().native_id.is_some());
    }

    let after = bench.after_power_cut();
    let workbench = after.now();
    let needs = workbench.overview(None, Timestamp::now()).needs_you;
    let [Need::CutOff(workers)] = &needs[..] else {
        panic!("{needs:#?}");
    };
    assert_eq!(workers.len(), 2);
    for worker in workers {
        after.does(SessionCommand::Resume(worker.id));
    }
    let actors = [after.stage.enter(), after.stage.enter()];
    for actor in &actors {
        assert!(actor.begins().contains("in the middle of your last turn"));
    }
    let needs = after.now().overview(None, Timestamp::now()).needs_you.len();
    assert_eq!(needs, 0);
}

#[test]
fn what_the_user_types_on_a_terminal_begins_something_new() {
    let bench = Bench::new();
    on_terminals(&bench);
    let (bot, ada) = bench.busy_bot("Ada");
    bench.bot("Grace");
    asks(&ada, "Grace", "Is the parser yours?");
    bench.does(ChainCommand::Stop(bench.now().chains[0].id));
    assert_eq!(ada.is_asked(), Asked::Interrupt);
    ada.ends(Outcome::Interrupted);
    // It goes on by itself, with what it has begun before, while the user types.
    ada.tell(Update::Signal(Signal::Working));
    bench.terminal(bench.home(bot)).type_text("Wait");
    ada.tell(Update::Signal(Signal::Working));
    let refused = say(&ada, "Grace", "And the tests?").unwrap_err();
    assert!(refused.contains("the user has stopped this"), "{refused}");
    ada.ends(Outcome::Completed);

    bench.terminal(bench.home(bot)).type_text("Begin anew\r");
    ada.tell(Update::Signal(Signal::Working));
    asks(&ada, "Grace", "And the tests?");
    assert_eq!(bench.now().chains.len(), 2);
}

/// Grace has begun to read a question of Ada, who waits for the answer.
struct Exchange {
    ada: Actor,
    grace: Actor,
    /// Grace.
    bot: BotId,
    /// The question.
    id: MessageId,
}

fn asked(bench: &Bench) -> Exchange {
    let (_, ada) = bench.busy_bot("Ada");
    let bot = bench.bot("Grace");
    let id = asks(&ada, "grace", "Is the parser yours?");
    ada.ends(Outcome::Completed);
    let grace = bench.stage.enter();
    let mail = grace.begins();
    let head = format!("id=\"{}\" from=\"Ada\" kind=\"question\"", id.0);
    assert!(
        mail.contains(&head) && mail.contains("Is the parser yours?"),
        "{mail}"
    );
    Exchange {
        ada,
        grace,
        bot,
        id,
    }
}

fn say(actor: &Actor, to: &str, text: &str) -> Result<String, String> {
    let question = json!({"to": to, "kind": "question", "text": text});
    actor.calls("send_message", question)
}

/// Asks a question, and returns the id that it has.
#[track_caller]
fn asks(actor: &Actor, to: &str, text: &str) -> MessageId {
    let told = say(actor, to, text).unwrap();
    let id = told.split("has the id ").nth(1).unwrap();
    let id = id.split('.').next().unwrap();
    MessageId(id.parse().unwrap())
}

/// Has every agent that starts from now on work in its own interface.
fn on_terminals(bench: &Bench) {
    let (name, value) = (AgentSettings::NAME.into(), json!({"mode": "Terminal"}));
    bench.does(Command::Set { name, value });
}

fn limits(bench: &Bench, value: serde_json::Value) {
    let name = Limits::NAME.into();
    bench.does(Command::Set { name, value });
}

/// Waits until a chain has reached this limit.
fn comes_to(bench: &Bench, limit: Limit) -> Arc<Workbench> {
    bench.sees(|workbench| {
        let mut chains = workbench.chains.iter();
        chains.any(|chain| chain.paused() == Some(limit))
    })
}

fn message(bench: &Bench, id: MessageId) -> Message {
    let workbench = bench.now();
    let mut messages = workbench.messages.iter();
    messages.find(|it| it.id == id).unwrap().clone()
}

fn last(bench: &Bench) -> Message {
    bench.now().messages.last().unwrap().clone()
}

fn delivery(bench: &Bench, id: MessageId) -> Delivery {
    message(bench, id).delivery
}
