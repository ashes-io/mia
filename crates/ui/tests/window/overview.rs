//! Everybody at once.

use gpui_kit::{Role, TestAppContext, test::TestQueryExt as _};
use mia_domain::{Active, Entry, Event, ItemCommand, Live, Passage, SessionState, Workbench};
use mia_ui::Language;

use crate::{
    sample::{self, Backstage, CELIA, ago, id, session},
    user::User,
};

fn english() -> Workbench {
    sample::workbench(Language::EN)
}

async fn at_the_overview(workbench: Workbench, cx: &mut TestAppContext) -> User<'_> {
    let mut user = User::of(workbench, cx).await;
    user.press("ctrl-k");
    user.type_in("Overview");
    user.press("enter");
    user
}

/// The names of the cards, in the order in which one reads them.
fn cards(user: &mut User) -> Vec<String> {
    user.names(Role::Article)
}

/// Whether this can be read on the card of this name.
fn says(user: &mut User, card: &str, text: &str) -> bool {
    user.see(|window| {
        let card = window.find_all_by_label(card);
        let card = card.iter().find(|it| it.role() == Some(Role::Article));
        let place = card.expect("the card is there").bounds();
        let found = window.find_all_by_label(text);
        found.iter().any(|it| place.contains(&it.bounds().center()))
    })
}

#[gpui_kit::test]
async fn everybody_who_is_active_has_a_card_and_those_who_need_the_user_come_first(
    cx: &mut TestAppContext,
) {
    let mut user = at_the_overview(english(), cx).await;
    let active = english();
    let active = active.active(jiff::Timestamp::now());
    let needs = active
        .iter()
        .filter(|it| matches!(it, Active::NeedsYou { .. }))
        .count();
    assert_eq!((needs, cards(&mut user).len()), (2, active.len()));
    assert_eq!(cards(&mut user)[0], "Fix the stream decoder");
    assert!(user.sees(&format!("All {}", active.len())));

    assert!(user.sees("Begin a session"));

    user.click("Waits for you 2");
    assert_eq!(cards(&mut user).len(), 2);
    assert!(!user.sees("Begin a session"));
}

#[gpui_kit::test]
async fn a_question_is_answered_on_its_card(cx: &mut TestAppContext) {
    let mut user = at_the_overview(english(), cx).await;
    let question = "All tests pass. Merge into main now?";
    assert!(says(&mut user, "Fix the stream decoder", question));
    user.click("Merge");
    let answer = ItemCommand::Answer {
        item: id(12),
        words: "Merge".into(),
    };
    assert_eq!(user.asked(), [answer.into()]);
}

#[gpui_kit::test]
async fn whoever_answers_on_a_card_stays_there(cx: &mut TestAppContext) {
    let mut user = at_the_overview(english(), cx).await;
    let is_there = |user: &mut User| user.names(Role::Heading).contains(&"Overview".into());
    user.click("In your own words");
    assert!(is_there(&mut user));
    user.click("Not yet");
    assert!(is_there(&mut user));
}

#[gpui_kit::test]
async fn a_card_shows_what_the_agent_says_and_leads_to_its_session(cx: &mut TestAppContext) {
    let mut workbench = Workbench {
        sessions: vec![session(
            30,
            mia_domain::Role::Direct,
            "Two columns for the checkout",
            SessionState::Working,
            12,
        )],
        ..english()
    };
    workbench.items.clear();
    workbench.messages = Default::default();
    workbench.automations.clear();
    let mut user = User::with(
        Ok(std::sync::Arc::new(workbench)),
        Backstage::with([(id(30), sample::Talk::default())]),
        cx,
    )
    .await;
    user.press("ctrl-k");
    user.type_in("Overview");
    user.press("enter");
    let card = "Two columns for the checkout";
    assert_eq!(cards(&mut user), [card]);

    let said = Event::new(ago(0), Entry::Passage(Passage::Text("Almost done.".into())));
    let backstage = user.backstage.clone();
    user.act(|_, cx| backstage.tell(id(30), vec![said], Live::default(), cx));
    assert!(says(&mut user, card, "Almost done."));

    user.click(card);
    assert!(user.names(Role::Group).contains(&card.into()));
}

#[gpui_kit::test]
async fn a_card_says_what_the_agent_is_doing_and_how_far_it_is(cx: &mut TestAppContext) {
    let talk = sample::emoji(Language::EN);
    let mut user = User::with(
        Ok(std::sync::Arc::new(english())),
        Backstage::with([(id(13), talk)]),
        cx,
    )
    .await;
    user.press("ctrl-k");
    user.type_in("Overview");
    user.press("enter");
    let card = "Test four-byte emoji";
    assert!(says(&mut user, card, "Running cargo test --test emoji"));
    assert!(says(&mut user, card, "Cut at every place, step 3 of 5"));
}

#[gpui_kit::test]
async fn whoever_finds_nobody_at_work_can_begin_something(cx: &mut TestAppContext) {
    let mut workbench = english();
    workbench
        .sessions
        .retain(|it| it.role == mia_domain::Role::Home(sample::space(CELIA)));
    workbench.sessions[0].state = SessionState::Idle(None);
    workbench.items.clear();
    workbench.messages = Default::default();
    workbench.automations.clear();
    let mut user = at_the_overview(workbench, cx).await;
    assert!(user.sees("Nobody is at work"));
    user.click("Begin a session");
    assert!(user.sees("What is to be done"));
    assert!(user.sees("Direct session…"));
}

#[gpui_kit::test]
async fn a_tall_question_does_not_stretch_its_neighbour(cx: &mut TestAppContext) {
    let mut workbench = english();
    let long_question = (1..=18)
        .map(|n| format!("Line {n}: verify migration step and rollback plan before cutover."))
        .collect::<Vec<_>>()
        .join("\n");
    let item = workbench
        .items
        .iter_mut()
        .find(|it| it.id == id(12))
        .unwrap();
    let _ = item.proceed(ago(2));
    item.ask(
        mia_domain::Decision {
            question: long_question,
            answers: vec![mia_domain::Answer {
                text: "Proceed".into(),
                recommended: true,
                ..Default::default()
            }],
            several: false,
            changes_of: None,
        },
        ago(1),
    )
    .unwrap();

    let mut user = at_the_overview(workbench, cx).await;
    user.resize(1400., 900.);
    let (tall, neighbour) = user.see(|window| {
        let find_card = |label: &str| {
            window
                .find_all_by_label(label)
                .into_iter()
                .find(|it| it.role() == Some(Role::Article))
                .expect(label)
                .bounds()
        };
        (
            find_card("Fix the stream decoder"),
            find_card("Test four-byte emoji"),
        )
    });
    assert!(
        tall.size.height - neighbour.size.height > gpui_kit::px(30.),
        "cards align to top without stretching neighbours: tall={tall:?}, neighbour={neighbour:?}"
    );
    assert!(
        tall.size.height <= gpui_kit::px(390.),
        "tall card body stays bounded: tall={tall:?}"
    );
}
