//! What the user does with changes after looking through them.

use gpui_kit::{Role as Part, TestAppContext};
use mia_domain::*;
use mia_models::{Draft, Helper};
use mia_ui::*;
use serde_json::json;
use uuid::Uuid;

use crate::{
    review::{Open, WORKER, open, opened},
    sample::{self, id},
    user::User,
};

fn deed(deed: Deed) -> Command {
    Command::Changes {
        worker: id(WORKER),
        deed,
    }
}

/// The window with changes that stand like this towards the branch they are for.
async fn standing(standing: Standing, uncommitted: bool, cx: &mut TestAppContext) -> User<'_> {
    let (review, lines) = sample::changes::review(Language::EN);
    let mut changes = Changes::clone(&review.changes);
    if uncommitted {
        changes.uncommitted = vec!["README.md".into()];
    }
    let review = Review {
        changes: changes.into(),
        standing,
    };
    let compare = move |file: &ChangedFile| Ok(lines[&file.path].clone());
    opened(WORKER, json!({}), review, compare, cx).await
}

const FITS: Standing = Standing::Clean {
    target_has_moved: false,
};

fn seen() -> Snapshot {
    sample::changes::review(Language::EN)
        .0
        .changes
        .snapshot
        .clone()
}

const FOOT: &str = "landing";

#[gpui_kit::test]
async fn what_is_committed_is_merged_with_one_click(cx: &mut TestAppContext) {
    let mut user = standing(FITS, false, cx).await;
    user.click_in(FOOT, "Merge into main");
    let merge = Deed::Merge {
        seen: seen(),
        message: "Fix the stream decoder".into(),
    };
    assert_eq!(user.asked(), [deed(merge)]);
}

#[gpui_kit::test]
async fn a_commit_gets_a_message_that_a_helper_can_write(cx: &mut TestAppContext) {
    let mut user = standing(FITS, true, cx).await;
    user.click_in(FOOT, "Merge into main");
    assert!(user.asked().is_empty());
    let draft = |text: &str| Draft {
        text: text.into(),
        fallback: None,
    };
    let drafts = user.backstage.drafts.clone();
    drafts.borrow_mut().insert(
        Helper::CommitMessage,
        draft("Decode split characters\n\nAt most three bytes wait.\n"),
    );
    user.click("Have it written");
    user.press("end");
    user.fill("Commit message", "Decode characters that are split");
    user.click_in(FOOT, "Merge into main");
    let merge = Deed::Merge {
        seen: seen(),
        message: "Decode characters that are split".into(),
    };
    assert_eq!(user.asked(), [deed(merge)]);
    assert!(!user.sees("Commit message"), "the form is closed");

    // Without anyone to write it, the user is told, and what is there stays.
    drafts.borrow_mut().insert(Helper::CommitMessage, draft(""));
    user.click_in(FOOT, "Merge into main");
    user.click("Have it written");
    assert!(user.sees(
        "No agent is ready to write this yet. Install or set up an agent in the settings, under Agents."
    ));
    user.act(|_, cx| mia_ui::choose_language(Some(mia_ui::Language::ZH_HANS), cx));
    assert!(!user.sees(
        "No agent is ready to write this yet. Install or set up an agent in the settings, under Agents."
    ));
    user.act(|_, cx| mia_ui::choose_language(Some(mia_ui::Language::EN), cx));
    user.click("Cancel");
    assert_eq!(user.asked().len(), 1);
}

#[gpui_kit::test]
async fn a_pull_request_gets_a_title_and_a_text(cx: &mut TestAppContext) {
    let mut user = standing(FITS, true, cx).await;
    let draft = Draft {
        text: "Decode split characters\n\nThe tail waits for the next chunk.".into(),
        fallback: None,
    };
    let drafts = user.backstage.drafts.clone();
    drafts.borrow_mut().insert(Helper::PullRequest, draft);
    user.click_in(FOOT, "Open a pull request");
    user.click("Have it written");
    user.click("Open a pull request to main");
    let title = "Decode split characters";
    let propose = Deed::Propose {
        seen: seen(),
        message: title.into(),
        title: title.into(),
        text: "The tail waits for the next chunk.".into(),
    };
    assert_eq!(user.asked(), [deed(propose)]);
}

#[gpui_kit::test]
async fn conflicts_are_for_the_worker_to_resolve(cx: &mut TestAppContext) {
    let files = vec!["README.md".into(), "crates/decoder/src/lib.rs".into()];
    let mut user = standing(Standing::Conflicts(files), false, cx).await;
    assert!(user.sees("Conflicts with main in README.md and lib.rs"));
    user.click("Have the worker resolve it");
    let asked = user.asked();
    let [
        Command::Changes {
            deed: Deed::SendBack(text),
            ..
        },
    ] = &asked[..]
    else {
        panic!("{asked:?}");
    };
    assert!(text.contains("- `crates/decoder/src/lib.rs`"), "{text}");
}

#[gpui_kit::test]
async fn discarding_asks_once_and_names_what_is_lost(cx: &mut TestAppContext) {
    let mut user = standing(FITS, true, cx).await;
    let loss = Loss {
        files: vec!["README.md".into()],
        commits: vec![
            Commit {
                id: CommitId("2".into()),
                subject: "Fix it".into(),
            };
            2
        ],
        ..Loss::default()
    };
    user.backstage.loss.replace(loss.clone());
    user.click("More");
    user.click("Discard…");
    assert!(user.sees(
        "This is lost for good: 1 file that is not committed, 2 commits that exist only here."
    ));
    assert!(user.asked().is_empty());
    user.click("Discard");
    assert_eq!(user.asked(), [deed(Deed::Discard(loss))]);
}

#[gpui_kit::test]
async fn why_something_was_not_done_stands_where_it_was_wanted(cx: &mut TestAppContext) {
    let mut user = standing(FITS, false, cx).await;
    let hurdle = Hurdle::InTheWay {
        folder: "/work/shop-web".into(),
        files: vec!["README.md".into()],
    };
    user.backstage.refuses.replace(Some(hurdle.into()));
    user.click_in(FOOT, "Merge into main");
    assert!(user.sees("your own changes to README.md in shop-web are not committed"));
    user.backstage.refuses.take();
    user.click_in(FOOT, "Merge into main");
    assert_eq!(user.asked().len(), 2);
}

#[gpui_kit::test]
async fn comments_wait_until_they_go_to_the_worker_as_one_message(cx: &mut TestAppContext) {
    let Open { mut user, .. } = open(cx).await;
    user.click("stream.rs, 9 added, 0 removed");
    user.press("enter f7 c");
    user.type_in("Test an emoji, too.");
    user.press("enter");
    assert!(user.sees("Test an emoji, too."));
    user.click("README.md, 1 added, 1 removed");
    assert!(!user.sees("Test an emoji, too."));
    user.press("enter f7 c");
    user.type_in("Not needed.");
    user.press("enter");
    assert!(user.asked().is_empty());
    assert_eq!(
        user.kept("reviews").unwrap()[Uuid::from_u128(WORKER).to_string()]["comments"][1]["text"],
        "Not needed."
    );

    // Nothing gets lost if they do not arrive.
    user.backstage.refuses.replace(Some(Refused::Quitting));
    user.click("Send 2 comments to the worker");
    user.backstage.refuses.take();
    user.click("Send 2 comments to the worker");
    let asked = user.asked();
    let Command::Changes {
        deed: Deed::SendBack(text),
        ..
    } = &asked[1]
    else {
        panic!("{asked:?}");
    };
    let begins = "I have looked at your changes. Please see to this:\n\n\
        `crates/decoder/tests/stream.rs`, from line 8 to line 16:\n\n> \n> #[test]\n";
    assert!(text.starts_with(begins), "{text}");
    assert!(text.ends_with("\n\nNot needed."), "{text}");
    assert!(!user.sees("Not needed."));
}

#[gpui_kit::test]
async fn a_comment_can_be_changed_and_taken_back(cx: &mut TestAppContext) {
    let Open { mut user, .. } = open(cx).await;
    user.click("lib.rs, 14 added, 5 removed");
    user.press("enter f7 c");
    // Here these are letters, and no longer the keys of the review.
    user.press("c space");
    assert!(!user.sees("1 of 7 seen"));
    user.type_in("Why?");
    user.press("escape");
    assert!(!user.sees("Why?"));
    user.press("c");
    user.type_in("How?");
    user.press("enter");
    user.click("Change");
    user.press("ctrl-a");
    user.type_in("When?");
    user.press("enter");
    assert!(user.sees("When?") && !user.sees("How?"));
    user.click("Send to Celia");
    let asked = user.asked();
    assert!(
        matches!(&asked[..], [Command::Changes { deed: Deed::Discuss(text), .. }] if text.contains("When?")),
        "{asked:?}"
    );
}

/// The comments that wait, by what they say.
fn waiting(user: &User) -> Vec<String> {
    let notes = user.kept("reviews").unwrap();
    let comments = &notes[Uuid::from_u128(WORKER).to_string()]["comments"];
    let comments = comments.as_array().into_iter().flatten();
    let texts = comments.map(|comment| comment["text"].as_str().unwrap().to_owned());
    texts.collect()
}

#[gpui_kit::test]
async fn a_comment_that_is_begun_stays_when_another_is_written(cx: &mut TestAppContext) {
    let Open { mut user, .. } = open(cx).await;
    let file = "lib.rs, 14 added, 5 removed";
    user.click(file);
    user.press("enter f7 c");
    user.type_in("Why?");
    user.click(file);
    user.press("enter f7 c");
    user.type_in("How?");
    user.press("enter");
    assert_eq!(waiting(&user), ["Why?", "How?"]);
}

#[gpui_kit::test]
async fn a_comment_that_is_sent_while_it_is_changed_becomes_another(cx: &mut TestAppContext) {
    let Open { mut user, .. } = open(cx).await;
    user.click("lib.rs, 14 added, 5 removed");
    user.press("enter f7 c");
    user.type_in("Why?");
    user.click("Add comment");
    user.click("Change");
    user.press("ctrl-a");
    user.type_in("When?");
    user.click("Send 1 comment to the worker");
    assert!(
        user.kept("reviews")
            .unwrap()
            .as_object()
            .unwrap()
            .is_empty()
    );
    user.click("Save");
    assert_eq!(waiting(&user), ["When?"]);
}

#[gpui_kit::test]
async fn the_card_leads_to_the_changes_and_to_a_pull_request(cx: &mut TestAppContext) {
    let (review, lines) = sample::changes::review(Language::EN);
    let compare = move |file: &ChangedFile| Ok(lines[&file.path].clone());
    let mut user = opened(13, json!({}), review, compare, cx).await;
    assert!(user.names(Part::TreeItem).is_empty());
    user.open("Waits for you");
    user.click("Show changes");
    assert!(user.sees("7 files  ·  +39 −9"));
    user.open("Waits for you");
    user.click_in("inbox", "Open a pull request");
    assert!(user.sees("Open a pull request to main"));
}

#[gpui_kit::test]
async fn a_pull_request_says_how_it_is_doing(cx: &mut TestAppContext) {
    let mut user = standing(FITS, false, cx).await;
    let mut workbench = sample::workbench(Language::EN);
    let (review, _) = sample::changes::review(Language::EN);
    let mut sessions = workbench.sessions.iter_mut();
    let worker = sessions.find(|it| it.id == id(WORKER)).unwrap();
    sample::changes::leave(worker, review.changes.extent());
    let landing = worker.landing.as_mut().unwrap();
    landing.state = LandingState::Decided(Fate::Proposed);
    landing.pull_request = Some(PullRequest {
        number: 12,
        url: "https://github.com/lin/shop-web/pull/12".into(),
        base: "main".into(),
        state: PullRequestState::Open,
        head: CommitId("2".into()),
        checks: Checks::Failing(vec!["build".into(), "lint".into()]),
        review: Reviewed::Approved,
    });
    user.show(Ok(workbench));
    assert!(user.sees("Pull request #12: open  ·  failed: build, lint  ·  approved"));
    assert!(user.sees("Merge into main"));
    assert!(!user.sees("Open a pull request"));
}
