//! What agents do with mia's own tools, as their transcripts keep it.

use mia_domain::*;
use serde_json::json;

use crate::bench::*;

fn acts(entries: &[Entry]) -> Vec<Act> {
    let act = |entry: &Entry| match entry {
        Entry::Act(act) => Some(act.clone()),
        _ => None,
    };
    entries.iter().filter_map(act).collect()
}

#[test]
fn the_transcript_of_a_bot_names_what_it_did_in_the_workbench() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (bot, home) = bench.busy_bot("Ada");
    let other = bench.bot("Grace");
    home.calls("overview", json!({})).unwrap();
    let item = json!({"title": "Parser", "done_means": "It parses."});
    home.calls("create_item", item).unwrap();
    let job = json!({"project": "decoder", "task": "Fix the parser", "item": 1});
    home.calls("start_worker", job).unwrap();
    let worker = json!({"worker": "Fix the parser"});
    home.calls("read_worker", worker.clone()).unwrap();
    home.calls("stop_worker", worker).unwrap();
    let question = json!({"question": "Which grammar?", "item": 1});
    home.calls("ask_user", question).unwrap();
    let note = json!({"to": "Grace", "kind": "note", "text": "The parser waits."});
    home.calls("send_message", note).unwrap();

    let home = bench.home(bot);
    let done = acts(&bench.reads(home, |entries| acts(entries).len() == 7));
    let workbench = bench.now();
    let item = workbench.items[0].id;
    let worker = bench.worker("Fix the parser");
    let message = |to: Party| {
        let mut messages = workbench.messages.iter();
        messages.find(|it| it.to == to).unwrap().id
    };
    let decision = Decision {
        question: "Which grammar?".into(),
        ..Decision::default()
    };
    let expected = [
        Act::LookedAround,
        Act::Created(item),
        Act::Sent(message(Party::Worker(worker))),
        Act::Read(Party::Worker(worker)),
        Act::Stopped(worker),
        Act::Moved(item, ItemState::NeedsYou(decision)),
        Act::Sent(message(Party::Bot(space(other)))),
    ];
    assert_eq!(done, expected);
}

#[test]
fn what_a_worker_did_with_mias_tools_can_be_read_by_its_bot() {
    let bench = Bench::new();
    bench.repository("decoder");
    let (_, home) = bench.busy_bot("Ada");
    let job = json!({"project": "decoder", "task": "Fix the parser"});
    home.calls("start_worker", job).unwrap();
    let worker = bench.stage.enter();
    worker.begins();
    let note = json!({"kind": "note", "text": "The grammar is odd."});
    worker.calls("message_bot", note).unwrap();

    let told = home.calls("read_worker", json!({"worker": "Fix the parser"}));
    let told = told.unwrap();
    assert!(
        told.contains("It wrote to `Ada`: The grammar is odd."),
        "{told}"
    );
}

#[test]
fn a_plan_that_is_given_up_keeps_its_name() {
    let bench = Bench::new();
    let (bot, home) = bench.busy_bot("Ada");
    let plan = json!({"name": "Morning", "cron": "0 9 * * *", "instructions": "Look."});
    home.calls("set_automation", plan).unwrap();
    let automation = bench.now().automations[0].id;
    home.calls("delete_automation", json!({"name": "morning"}))
        .unwrap();

    let done = bench.reads(bench.home(bot), |entries| acts(entries).len() == 2);
    let expected = [Act::Planned(automation), Act::Unplanned("Morning".into())];
    assert_eq!(acts(&done), expected);
}

#[test]
fn what_mia_refuses_was_not_done() {
    let bench = Bench::new();
    let (bot, home) = bench.busy_bot("Ada");
    let nobody = json!({"to": "Grace", "kind": "note", "text": "Hello"});
    home.calls("send_message", nobody).unwrap_err();
    home.calls("overview", json!({})).unwrap();

    let done = bench.reads(bench.home(bot), |entries| !acts(entries).is_empty());
    assert_eq!(acts(&done), [Act::LookedAround]);
}
