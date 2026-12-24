//! The changes of workers, and what the user does with them.

use gpui_kit::TestAppContext;
use mia_domain::*;
use mia_ui::*;

use crate::{
    sample::{self, ago, id},
    user::User,
};

const WORKER: u128 = 12;

/// Celia's worker on item 12 is done, and has left these changes for the user to decide on.
fn landed(verdict: Verdict) -> Workbench {
    let mut workbench = sample::workbench(Language::English);
    let mut sessions = workbench.sessions.iter_mut();
    let worker = sessions.find(|it| it.id == id(WORKER)).unwrap();
    let extent = Extent {
        files: 3,
        added: 40,
        removed: 7,
        snapshot: snapshot(),
    };
    sample::changes::leave(worker, extent);
    worker.verdict = Some(verdict);
    workbench
}

fn snapshot() -> Snapshot {
    Snapshot {
        head: Some(CommitId("2".into())),
        tree: "3".into(),
    }
}

/// The bot of the worker asks for nothing by itself.
fn unasked(mut workbench: Workbench) -> Workbench {
    let item = workbench.items.iter_mut().find(|item| item.id == id(12));
    item.unwrap().proceed(ago(4)).unwrap();
    workbench
}

fn merge() -> Command {
    Command::Changes {
        worker: id(WORKER),
        deed: Deed::Merge {
            seen: snapshot(),
            message: "Fix the stream decoder".into(),
        },
    }
}

#[gpui_kit::test]
async fn changes_are_merged_from_the_card_that_asks_about_them(cx: &mut TestAppContext) {
    let workbench = unasked(landed(Verdict::Succeeded));
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("Inbox, Two things need you"));
    let question = "The work is done. What becomes of the changes?";
    assert!(user.sees(question));
    assert!(user.sees("3 files  ·  +40 −7"));
    user.click("Merge into main");
    assert_eq!(user.asked(), [merge()]);
    user.click("Not yet");
    let put_off = Command::Changes {
        worker: id(WORKER),
        deed: Deed::PutOff,
    };
    assert_eq!(user.asked()[1], put_off);
}

#[gpui_kit::test]
async fn changes_are_decided_on_beside_the_work_of_their_item(cx: &mut TestAppContext) {
    let mut workbench = unasked(landed(Verdict::Succeeded));
    let mut user = User::of(workbench.clone(), cx).await;
    user.resize(1400., 1600.);
    user.click("Celia  ·  Fix the stream decoder");
    user.click("Side panel");
    user.click("Items");
    let worker = "Fix the stream decoder, Celia  ·  shop-web  ·  Done  ·  ";
    assert!(user.sees(&format!("{worker}Changes wait for you, 12 min")));
    user.click_in("item", "Merge into main");
    assert_eq!(user.asked(), [merge()]);

    let mut sessions = workbench.sessions.iter_mut();
    let landing = &mut sessions.find(|it| it.id == id(WORKER)).unwrap().landing;
    landing.as_mut().unwrap().state = LandingState::Decided(Fate::Merged);
    user.show(Ok(workbench));
    assert!(!user.sees("The work is done. What becomes of the changes?"));
    assert!(user.sees(&format!("{worker}Merged, 12 min")));
}

#[gpui_kit::test]
async fn work_that_was_not_finished_is_said_to_be(cx: &mut TestAppContext) {
    let workbench = unasked(landed(Verdict::Missing(NoReport::ProgramEnded)));
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("The work ended before it was done. What becomes of the changes?"));
}

#[gpui_kit::test]
async fn a_question_about_an_item_comes_with_the_changes_of_its_workers(cx: &mut TestAppContext) {
    let mut user = User::of(landed(Verdict::Succeeded), cx).await;
    assert!(user.sees("Inbox, Two things need you"));
    assert!(user.sees("All tests pass. Merge into main now?"));
    assert!(user.sees("Fix the stream decoder  ·  3 files  ·  +40 −7"));
    user.click("Merge into main");
    assert_eq!(user.asked(), [merge()]);
}

#[gpui_kit::test]
async fn a_bot_that_asks_about_changes_can_also_be_answered_in_words(cx: &mut TestAppContext) {
    let mut workbench = unasked(landed(Verdict::Succeeded));
    let question = Decision {
        question: "I would merge it. You too?".into(),
        answers: Vec::new(),
        several: false,
        changes_of: Some(id(WORKER)),
    };
    let item = workbench.items.iter_mut().find(|item| item.id == id(12));
    item.unwrap().ask(question, ago(3)).unwrap();
    let mut user = User::of(workbench, cx).await;
    assert!(user.sees("I would merge it. You too?") && user.sees("Merge into main"));
    user.click("In your own words");
    user.type_in("Is it fast enough?");
    user.press("enter");
    let answer = ItemCommand::Answer {
        item: id(12),
        text: "Is it fast enough?".into(),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn what_keeps_changes_from_being_merged_is_named(cx: &mut TestAppContext) {
    let mut user = User::of(landed(Verdict::Succeeded), cx).await;
    let files = |names: &[&str]| {
        names
            .iter()
            .map(|name| format!("src/{name}").into())
            .collect()
    };
    for (hurdle, words) in [
        (
            Hurdle::Conflicts(files(&["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"])),
            "both sides have changed a.rs, b.rs, c.rs and 2 more",
        ),
        (
            Hurdle::InTheWay {
                folder: "/work/shop-web".into(),
                files: files(&["a.rs"]),
            },
            "your own changes to a.rs in shop-web are not committed",
        ),
        (
            Hurdle::Changed,
            "the changes are others by now, so look at them once more",
        ),
    ] {
        user.backstage.refuses.replace(Some(hurdle.into()));
        user.click("Merge into main");
        assert!(user.sees(&format!("That was not done: {words}")));
    }
}
