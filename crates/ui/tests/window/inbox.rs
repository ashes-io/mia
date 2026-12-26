//! The page of everything that waits for the user.

use std::sync::Arc;

use gpui_kit::{Role, TestAppContext};
use mia_domain::{ItemCommand, Workbench};
use mia_ui::Language;

use crate::{
    sample::{self, Backstage, id},
    user::User,
};

async fn at_the_inbox(workbench: Workbench, cx: &mut TestAppContext) -> User<'_> {
    let mut user = User::of(workbench, cx).await;
    user.press("ctrl-k");
    user.type_in("Waits for you");
    user.press("enter");
    user
}

#[gpui_kit::test]
async fn what_waits_is_answered_there_and_what_goes_on_is_below(cx: &mut TestAppContext) {
    let mut user = at_the_inbox(sample::workbench(Language::EN), cx).await;
    user.resize(1400., 1400.);
    assert!(user.sees("Two things need you"));
    assert!(user.sees("May Docs use a tool?"));
    assert!(user.sees("In progress"));

    let merge = user.find("Merge").bounds();
    let works = user.names(Role::Button);
    let find_work = |prefix: &str| {
        works
            .iter()
            .find(|name| name.starts_with(prefix))
            .expect(prefix)
            .clone()
    };
    let emoji = user.find(&find_work("Test four-byte emoji")).bounds();
    let review = user.find(&find_work("Review pull request 214")).bounds();
    assert!(
        emoji.top() - merge.bottom() >= gpui_kit::px(58.),
        "in-progress group needs breathing room below decisions: merge={merge:?}, emoji={emoji:?}"
    );
    assert!(
        (review.top() - emoji.bottom()).abs() >= gpui_kit::px(1.),
        "work groups in a long list are separated by a hairline: emoji={emoji:?}, review={review:?}"
    );

    user.click("Merge");
    let answer = ItemCommand::Answer {
        item: id(12),
        words: "Merge".into(),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn work_in_progress_says_what_is_done_there_and_how_far_it_is(cx: &mut TestAppContext) {
    let talk = sample::emoji(Language::EN);
    let workbench = sample::workbench(Language::EN);
    let backstage = Backstage::with([(id(13), talk)]);
    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.press("ctrl-k");
    user.type_in("Waits for you");
    user.press("enter");
    let row = "Test four-byte emoji, Celia  ·  Running cargo test --test emoji, \
               Cut at every place, step 3 of 5";
    let works = user.names(Role::Button);
    assert!(works.iter().any(|name| name.starts_with(row)), "{works:?}");
}

#[gpui_kit::test]
async fn a_piece_of_work_leads_to_its_session(cx: &mut TestAppContext) {
    let mut user = at_the_inbox(sample::workbench(Language::EN), cx).await;
    let session = "Test four-byte emoji";
    let work = user.names(Role::Button);
    let work = work.iter().find(|name| name.starts_with(session));
    let work = work.expect("the work is listed").clone();
    user.click(&work);
    assert!(user.names(Role::Group).contains(&session.into()));
}

#[gpui_kit::test]
async fn what_the_user_has_decided_today_can_be_looked_up(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    let item = workbench.items.iter_mut().find(|item| item.number == 12);
    let decided = item.unwrap().decide("Merge", jiff::Timestamp::now());
    assert!(decided.is_ok());
    let mut user = at_the_inbox(workbench, cx).await;
    assert!(user.sees("One thing needs you"));
    assert!(user.sees("Decided today"));
    let row = "All tests pass. Merge into main now?, Celia  ·  You: Merge, now";
    assert!(user.names(Role::Button).contains(&row.into()));
    user.click(row);
    assert!(user.sees("Fix the stream decoder"));
}

#[gpui_kit::test]
async fn when_nothing_waits_the_page_says_so(cx: &mut TestAppContext) {
    let mut user = at_the_inbox(Workbench::default(), cx).await;
    assert!(user.sees("All quiet"));
}

#[gpui_kit::test]
async fn empty_pages_keep_their_header_and_lead_back_to_the_sessions_in_a_narrow_window(
    cx: &mut TestAppContext,
) {
    let mut quiet = sample::workbench(Language::EN);
    quiet.items.clear();
    quiet.automations.clear();
    quiet.missions.clear();
    quiet.messages = Default::default();
    quiet.sessions.retain(|it| it.id == id(14));
    quiet.sessions[0].state = mia_domain::SessionState::Idle(None);

    let mut user = User::of(quiet, cx).await;
    user.open("214");
    user.resize(780., 600.);

    for place in ["Waits for you", "Overview", "Automations"] {
        user.open(place);
        assert!(
            user.sees(place),
            "{place} keeps its page heading when empty"
        );
        assert!(
            user.sees("Side column"),
            "{place} keeps the side column drawer button when empty"
        );
        assert!(
            user.sees("Back to the sessions"),
            "{place} offers a direct way back to sessions below 860 pt"
        );
    }

    user.click("Back to the sessions");
    assert!(user.sees("Review pull request 214"));

    user.open("Overview");
    assert!(user.sees("Nobody is at work"));
    user.press("escape");
    assert!(
        user.sees("Review pull request 214"),
        "Escape leaves an idle top-level page back to the open panes"
    );
}
