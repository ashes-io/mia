//! Work that is tracked, and the user's decisions about it.

use jiff::Timestamp;
use mia_domain::*;
use serde_json::json;

use crate::bench::*;

#[test]
fn a_question_needs_the_user_and_the_answer_reaches_whoever_asked_as_their_word() {
    let bench = Bench::new();
    let (_, home) = bench.busy_bot("Ada");
    let item = json!({"title": "Ship 2.0", "done_means": "It is on the server."});
    home.calls("create_item", item).unwrap();
    let answers = ["Now", "Tomorrow"];
    let question =
        json!({"question": "When?", "answers": answers, "recommended": "Now", "item": 1});
    home.calls("ask_user", question.clone()).unwrap();
    let again = home.calls("ask_user", question).unwrap_err();
    assert!(again.contains("already waits"), "{again}");
    home.ends(Outcome::Completed);

    let workbench = bench.sees(|workbench| {
        !workbench
            .overview(None, Timestamp::now())
            .needs_you
            .is_empty()
    });
    let [Need::Decision { item, decision }] =
        workbench.overview(None, Timestamp::now()).needs_you[..]
    else {
        panic!("{:#?}", workbench.overview(None, Timestamp::now()));
    };
    assert_eq!((&*item.title, &*decision.question), ("Ship 2.0", "When?"));
    assert!(decision.answers[0].recommended);
    let words = "Tomorrow, after lunch".into();
    let item = item.id;
    bench.does(ItemCommand::Answer { item, words });
    let answer = home.is_sent();
    assert_eq!(answer.author, mia_agents::Author::User);
    assert!(answer.text.contains("> When?"), "{}", answer.text);
    assert!(
        answer.text.ends_with("Tomorrow, after lunch"),
        "{}",
        answer.text
    );
    let state = bench.now().item(item).unwrap().state().clone();
    assert_eq!(state, ItemState::InProgress);

    let words = "Now".into();
    let late = bench.tries(ItemCommand::Answer { item, words });
    assert_eq!(late, Err(Refused::Item(ItemError::NothingToDecide)));
}

#[test]
fn a_question_without_an_item_gets_one() {
    let bench = Bench::new();
    let (bot, home) = bench.busy_bot("Ada");
    let question = json!({"question": "Coffee or tea?"});
    let told = home.calls("ask_user", question).unwrap();
    assert!(told.contains("#1"), "{told}");
    let workbench = bench.sees(|workbench| !workbench.items.is_empty());
    let item = &workbench.items[0];
    assert_eq!((&*item.title, item.owner), ("Coffee or tea?", space(bot)));
}

#[test]
fn an_answer_goes_to_the_worker_that_asked_or_to_its_bot_once_the_job_is_over() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (_, home) = bench.busy_bot("Ada");
    let item = json!({"title": "Parser", "done_means": "It parses."});
    home.calls("create_item", item).unwrap();
    let job = json!({"project": "decoder", "task": "Fix the parser", "item": 1});
    home.calls("start_worker", job).unwrap();
    let worker = bench.stage.enter();
    worker.begins();
    let question = json!({"question": "Which grammar?"});
    worker.calls("ask_user", question.clone()).unwrap();
    worker.ends(Outcome::Completed);
    let item = bench.now().items[0].id;
    let answer = |text: &str| {
        let words = text.into();
        bench.does(ItemCommand::Answer { item, words });
    };
    answer("The old one");
    assert!(worker.begins().ends_with("The old one"));

    worker.calls("ask_user", question).unwrap();
    let report = json!({"succeeded": true, "text": "It parses."});
    worker.calls("report", report).unwrap();
    worker.ends(Outcome::Completed);
    worker.leaves();
    home.ends(Outcome::Completed);
    home.does();
    answer("The new one");
    assert!(home.begins().ends_with("The new one"));
}

#[test]
fn an_item_is_kept_up_to_date_and_not_closed_while_a_worker_owes_its_report() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (_, home) = bench.busy_bot("Ada");
    let item = json!({"title": "Parser", "done_means": "It parses."});
    home.calls("create_item", item).unwrap();
    let state = || bench.now().items[0].state().clone();
    let update = |arguments| home.calls("update_item", arguments);
    let ci = json!({"item": 1, "state": "waiting", "waiting_on": "CI"});
    update(ci).unwrap();
    assert_eq!(state(), ItemState::Waiting { on: "CI".into() });
    let unknown = update(json!({"item": 7, "state": "done"})).unwrap_err();
    assert!(unknown.contains("no item #7"), "{unknown}");

    let job = json!({"project": "decoder", "task": "Fix the parser", "item": 1});
    home.calls("start_worker", job.clone()).unwrap();
    assert_eq!(state(), ItemState::InProgress);
    let worker = bench.stage.enter();
    worker.begins();
    let done = json!({"item": 1, "state": "done"});
    let early = update(done.clone()).unwrap_err();
    assert!(early.contains("has not reported yet"), "{early}");
    let item = bench.now().items[0].id;
    let cancel = bench.tries(ItemCommand::Cancel(item));
    assert_eq!(cancel, Err(Refused::Item(ItemError::WorkersRunning(1))));

    let report = json!({"succeeded": true, "text": "It parses."});
    worker.calls("report", report).unwrap();
    update(done).unwrap();
    assert_eq!(state(), ItemState::Done);
    let closed = home.calls("start_worker", job).unwrap_err();
    assert!(closed.contains("is closed"), "{closed}");
    bench.does(ItemCommand::Reopen(item));
    assert_eq!(state(), ItemState::InProgress);
}

#[test]
fn an_item_of_another_bot_is_none_of_ones_business() {
    let bench = Bench::new();
    let (_, ada) = bench.busy_bot("Ada");
    let item = json!({"title": "Parser", "done_means": "It parses."});
    ada.calls("create_item", item).unwrap();
    let (_, grace) = bench.busy_bot("Grace");
    let done = json!({"item": 1, "state": "done"});
    let refused = grace.calls("update_item", done).unwrap_err();
    assert!(refused.contains("You have no item #1"), "{refused}");
}

#[test]
fn an_item_from_the_user_waits_until_its_bot_is_told_to_begin() {
    let bench = Bench::new();
    let bot = bench.bot("Ada");
    let new = |title: &str| NewItem {
        id: new_id(),
        owner: space(bot),
        title: title.into(),
        done_means: "It parses.".into(),
    };
    let create = |item| bench.tries(ItemCommand::Create(item));
    assert_eq!(create(new(" ")), Err(Refused::Empty));
    let nobody = NewItem {
        owner: space(new_id()),
        ..new("Parser")
    };
    assert_eq!(create(nobody), Err(Refused::Gone));

    let item = new("Parser");
    let id = item.id;
    assert_eq!(create(item), Ok(()));
    assert_eq!(bench.now().items[0].state(), &ItemState::Planned);
    assert!(bench.stage.is_empty());

    bench.does(ItemCommand::Begin(id));
    assert_eq!(bench.stage.enter().does(), "#1 Parser\n\n- [ ] It parses.");
    assert_eq!(bench.now().items[0].state(), &ItemState::InProgress);

    bench.does(ItemCommand::Cancel(id));
    let begin = bench.tries(ItemCommand::Begin(id));
    assert_eq!(begin, Err(Refused::Item(ItemError::Closed)));
}
