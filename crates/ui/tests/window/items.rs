//! Items, what bots are told, and the user's own sessions.

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use mia_domain::*;
use mia_ui::Language;

use crate::{
    sample::{self, CELIA, DOCS, OTTO, id},
    user::User,
};

async fn user(cx: &mut TestAppContext) -> User<'_> {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.resize(1400., 1600.);
    user
}

/// The item that goes by this number.
fn numbered(number: u128) -> ItemId {
    id(number)
}

#[gpui_kit::test]
async fn the_way_of_an_item_from_a_question_to_its_end(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.open("stream decoder");
    assert!(user.sees("#12  ·  Needs you  ·  12 min"));
    assert!(user.sees("Characters split between two chunks arrive whole, and a test shows it."));
    assert!(user.sees("Asked you: All tests pass. Merge into main now?"));

    // mia has heard the answer, and the worker has reported.
    let mut workbench = sample::workbench(Language::EN);
    let item = workbench.items.iter_mut().find(|it| it.number == 12);
    let item = item.unwrap();
    item.decide("Merge", sample::ago(3)).unwrap();
    let worker = workbench.sessions.iter_mut().find(|it| it.id == id(12));
    worker.unwrap().verdict = Some(Verdict::Succeeded);
    user.show(Ok(workbench.clone()));
    // Nothing in the side panel matters any more, so it has closed itself.
    assert!(!user.sees("It is done"));
    user.click("Side panel");
    assert!(user.sees("You: Merge"));
    assert!(user.sees("Fix the stream decoder, shop-web  ·  Done, 12 min"));
    user.click("It is done");
    assert_eq!(user.asked(), [ItemCommand::Finish(numbered(12)).into()]);

    let item = workbench.items.iter_mut().find(|it| it.number == 12);
    item.unwrap().finish(0, sample::ago(0)).unwrap();
    user.show(Ok(workbench));
    user.backstage.sent.borrow_mut().clear();
    user.click("Take it up again");
    let again = [
        ItemCommand::Reopen(numbered(12)).into(),
        ItemCommand::Begin(numbered(12)).into(),
    ];
    assert_eq!(user.asked(), again);
}

#[gpui_kit::test]
async fn whoever_drops_an_item_knows_that_its_workers_stop(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.open("Sort out the error types");
    user.press("ctrl-shift-b");
    user.click("Items");
    user.click("Drop it");
    assert!(user.sees("Drop #15?"));
    user.click("Let it go on");
    assert_eq!(user.asked(), []);
    user.click("Drop it");
    user.click("Stop it and drop the item");
    let commands = [
        SessionCommand::Stop(id(15)).into(),
        SessionCommand::Stop(id(151)).into(),
        ItemCommand::Cancel(numbered(15)).into(),
    ];
    assert_eq!(user.asked(), commands);
}

#[gpui_kit::test]
async fn an_item_without_a_worker_opens_beside_the_home_of_its_bot(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.open("Split up the settings");
    assert!(user.sees("#18  ·  Planned  ·  2 d"));
    user.click("Begin now");
    assert_eq!(user.asked(), [ItemCommand::Begin(numbered(18)).into()]);

    // From there, all the items of the bot are one step away.
    user.click("All items");
    assert!(user.sees("New item"));
    user.click("Closed, 1");
    user.click("Speed up the start, #9, 1 h");
    assert!(user.sees("#9  ·  Done  ·  1 h"));
}

#[gpui_kit::test]
async fn a_bot_gets_a_new_item_now_or_later(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.click("Celia (Engineer), Needs you");
    user.click("New item");
    // Without a title, pressing Enter stays in the field instead of closing the dialog.
    user.press("enter");
    user.type_in("Speed up the tests");
    user.click("Done when");
    user.type_in("They take a minute.");
    user.click("Begin now");
    let asked = user.asked();
    let [Command::Item(ItemCommand::Create(item)), begin] = &asked[..] else {
        panic!("an item is created and begun, and not {asked:#?}");
    };
    assert_eq!(item.owner, sample::space(CELIA));
    assert_eq!(item.title, "Speed up the tests");
    assert_eq!(item.done_means, "They take a minute.");
    assert_eq!(*begin, ItemCommand::Begin(item.id).into());

    user.backstage.sent.borrow_mut().clear();
    user.open("new item for docs");
    user.type_in("Explain the grid");
    user.click("Note it for later");
    let asked = user.asked();
    let [Command::Item(ItemCommand::Create(item))] = &asked[..] else {
        panic!("an item is only created, and not {asked:#?}");
    };
    assert_eq!(
        (item.owner, &*item.title),
        (sample::space(DOCS), "Explain the grid")
    );
}

#[gpui_kit::test]
async fn what_a_bot_is_told_stays_in_the_field_until_it_has_got_it(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.click("Celia (Engineer), Needs you");
    user.backstage.refuses.replace(Some(Refused::Quitting));
    // The keyboard is in the field already.
    user.type_in("Merge it tomorrow");
    user.press("enter");
    user.backstage.refuses.replace(None);
    user.press("enter");
    user.press("enter");

    let say = Command::from(SessionCommand::Say {
        session: id(100 + CELIA),
        words: "Merge it tomorrow".into(),
        steer: false,
    });
    assert_eq!(user.asked(), [say.clone(), say]);
}

#[gpui_kit::test]
async fn an_item_for_a_paused_bot_is_only_noted(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.click("Otto (Engineer), Paused");
    user.click("New item");
    user.type_in("Remove the old parser");
    assert!(!user.sees("Begin now"));
    user.press("enter");
    let asked = user.asked();
    let [Command::Item(ItemCommand::Create(item))] = &asked[..] else {
        panic!("an item is only created, and not {asked:#?}");
    };
    assert_eq!(item.owner, sample::space(OTTO));
}

#[gpui_kit::test]
async fn a_session_of_ones_own_starts_with_the_chosen_agent(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.click("New session");
    user.click("Codex, 0.180.0");
    user.click("Terminal");
    user.click("Start the session");
    let asked = user.asked();
    let [Command::Session(SessionCommand::Start(new))] = &asked[..] else {
        panic!("a session is started, and not {asked:#?}");
    };
    assert_eq!(new.project, id(1));
    assert_eq!(new.agent.agent, AgentId("codex".into()));
    assert_eq!(new.mode, Some(Mode::Terminal));
    assert_eq!(new.permission, PermissionMode::Ask);

    // It is on the stage as soon as it is there.
    let mut workbench = sample::workbench(Language::EN);
    let mut session = Session::new(new.id, Role::Direct, new.agent.clone(), sample::ago(0));
    session.title = "Something new".into();
    workbench.sessions.push(session);
    user.show(Ok(workbench));
    let is_there = |window: &mut gpui_kit::Window| {
        let stage = window.within("stage");
        !stage.find_all_by_label("Something new").is_empty()
    };
    assert!(user.see(is_there));
}

#[gpui_kit::test]
async fn no_session_starts_in_a_project_that_is_not_trusted(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    for project in &mut workbench.projects {
        project.trusted = false;
    }
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 1600.);
    user.click("New session");
    user.click("Start the session");
    assert_eq!(user.asked(), []);
    user.click("Trust this project");
    let trust = ProjectCommand::Trust {
        project: id(1),
        trusted: true,
    };
    assert_eq!(user.asked(), [trust.into()]);
}

#[gpui_kit::test]
async fn empty_bot_items_offers_create_an_item_button(cx: &mut TestAppContext) {
    let mut user = user(cx).await;
    user.click("Otto (Engineer), Paused");
    if !user.sees("No items yet") {
        user.click("Side panel");
    }
    assert!(user.sees("No items yet"));
    user.click("Create an item");
    user.type_in("Audit dependencies");
    user.press("enter");
    let asked = user.asked();
    assert!(
        matches!(&asked[..], [Command::Item(ItemCommand::Create(item))] if item.title == "Audit dependencies"),
        "{asked:#?}"
    );
}
