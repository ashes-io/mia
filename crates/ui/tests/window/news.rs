//! How somebody with several sessions sees what has come of them, tells them apart, and gets to
//! the one that matters.

use gpui_kit::{MouseButton, Role, TestAppContext, test::TestWindowExt as _};
use mia_domain::{
    Dialog, Outcome, Role as SessionRole, Session, SessionCommand, SessionId, SessionState, Space,
    Workbench,
};
use mia_ui::Language;

use crate::{
    sample::{self, ago, id, session},
    start::fresh,
    user::User,
};

const FIRST: u128 = 501;
const SECOND: u128 = 502;

/// Two sessions of the user's own that are at work, the first of which is on screen.
fn two_at_work() -> Workbench {
    let mut workbench = fresh();
    let own = |n, title| session(n, SessionRole::Direct, title, SessionState::Working, 5);
    workbench.sessions = vec![own(FIRST, "Fix the decoder"), own(SECOND, "Write the docs")];
    workbench
}

fn known(workbench: &mut Workbench, n: u128) -> &mut Session {
    let mut sessions = workbench.sessions.iter_mut();
    sessions.find(|it| it.id == id::<SessionId>(n)).unwrap()
}

fn finish(workbench: &mut Workbench, n: u128, minutes: i64) {
    let session = known(workbench, n);
    session.state = SessionState::Idle(Some(Outcome::Completed));
    (session.since, session.finished) = (ago(minutes), Some(ago(minutes)));
}

/// The names of the sessions in the side column, from top to bottom, as far as the first comma.
fn sessions(user: &mut User) -> Vec<String> {
    user.see(|window| {
        let rows = window.within("of-projects").find_all_by_role(Role::Button);
        let names = rows.iter().filter_map(|it| it.label());
        let names = names.filter_map(|name| name.split_once(", "));
        names.map(|(name, _)| name.to_owned()).collect()
    })
}

/// Opens the menu of a session in the side column.
fn open_menu(user: &mut User, title: &str) {
    let row = user.see(|window| {
        let rows = window.within("of-projects").find_all_by_role(Role::Button);
        let is_it = |name: &str| name.split(", ").next() == Some(title);
        let row = rows.iter().find(|it| it.label().is_some_and(is_it));
        row.unwrap().bounds().center()
    });
    user.click_at(MouseButton::Right, row);
}

/// Those of them that are said to have news.
fn with_news(user: &mut User) -> Vec<String> {
    user.see(|window| {
        let rows = window.within("of-projects").find_all_by_role(Role::Button);
        let names = rows.iter().filter_map(|it| it.label());
        let names = names.filter(|name| name.contains(", not seen yet"));
        names
            .map(|name| name.split(", ").next().unwrap().to_owned())
            .collect()
    })
}

#[gpui_kit::test]
async fn what_finished_out_of_sight_is_marked_until_the_user_looks(cx: &mut TestAppContext) {
    let mut workbench = two_at_work();
    let mut user = User::of(workbench.clone(), cx).await;
    user.open("Fix the decoder");
    finish(&mut workbench, FIRST, 2);
    finish(&mut workbench, SECOND, 2);
    user.show(Ok(workbench.clone()));
    assert_eq!(with_news(&mut user), ["Write the docs"]);

    user.open("Write the docs");
    assert!(with_news(&mut user).is_empty());
    // It is the same when mia is opened again.
    user.pause();
    let seen = &user.kept("window").unwrap()["seen"];
    assert_eq!(seen.as_object().unwrap().len(), 2, "{seen}");

    // Another turn brings something new, also for a page that lies over the sessions.
    user.click("Overview");
    finish(&mut workbench, SECOND, 1);
    user.show(Ok(workbench));
    assert_eq!(with_news(&mut user), ["Write the docs"]);
    user.click("Back to the sessions");
    assert!(with_news(&mut user).is_empty());
}

#[gpui_kit::test]
async fn a_session_gets_another_title_from_its_menu(cx: &mut TestAppContext) {
    let mut user = User::of(two_at_work(), cx).await;
    user.open("Fix the decoder");
    let title = |title: &str| SessionCommand::Rename {
        session: id(FIRST),
        title: title.into(),
    };
    user.click("Session actions");
    user.choose("Rename");
    user.type_in("Decoder");
    user.press("enter");
    assert_eq!(user.asked(), [title("Decoder").into()]);

    open_menu(&mut user, "Fix the decoder");
    let entries = user.names(Role::MenuItem);
    // It has a pane already.
    assert!(!entries.contains(&"Open beside".into()), "{entries:#?}");
    user.choose("Rename");
    user.fill("Title", "  ");
    user.click("Save");
    assert_eq!(user.asked().len(), 1);
    user.fill("Title", "Faster decoder");
    user.click("Save");
    assert_eq!(user.asked().last(), Some(&title("Faster decoder").into()));
}

#[gpui_kit::test]
async fn a_worker_stands_below_the_session_it_works_for(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    let space = Space::in_project(id(sample::CELIA), id(1));
    let worker = |n, parent: u128| {
        let role = SessionRole::Worker {
            space,
            item: None,
            parent: Some(id(parent)),
        };
        session(n, role, &format!("Worker {n}"), SessionState::Working, 1)
    };
    let home = |n, title| session(n, SessionRole::Home(space), title, SessionState::Working, 5);
    workbench.missions.clear();
    workbench.sessions = vec![
        worker(603, FIRST),
        home(FIRST, "Fix the decoder"),
        home(SECOND, "Write the docs"),
        worker(604, SECOND),
        worker(605, 603),
        worker(606, 999),
    ];
    let mut user = User::of(workbench, cx).await;
    assert_eq!(
        sessions(&mut user),
        [
            "Fix the decoder",
            "Worker 603",
            "Worker 605",
            "Write the docs",
            "Worker 604",
            "Worker 606",
        ]
    );
}

#[gpui_kit::test]
async fn one_key_leads_to_what_waits_and_then_to_what_is_new(cx: &mut TestAppContext) {
    let mut workbench = two_at_work();
    let third = session(503, SessionRole::Direct, "Ask", SessionState::Working, 5);
    workbench.sessions.push(third);
    let mut user = User::of(workbench.clone(), cx).await;
    user.open("Fix the decoder");
    let open = |user: &mut User| {
        user.see(|window| {
            let rows = window.within("of-projects").find_all_by_role(Role::Button);
            let open = rows.iter().find(|it| it.selected() == Some(true));
            open.and_then(|it| it.label()?.split(", ").next().map(str::to_owned))
        })
    };
    user.press("ctrl-j");
    assert_eq!(open(&mut user).as_deref(), Some("Fix the decoder"));

    finish(&mut workbench, SECOND, 2);
    known(&mut workbench, 503).state = SessionState::Asking(Dialog::Question);
    user.show(Ok(workbench.clone()));
    user.press("ctrl-j");
    assert_eq!(open(&mut user).as_deref(), Some("Ask"));

    known(&mut workbench, 503).state = SessionState::Working;
    user.show(Ok(workbench));
    user.press("ctrl-shift-j");
    assert_eq!(open(&mut user).as_deref(), Some("Write the docs"));

    user.press("ctrl-n");
    assert!(user.sees("What is to be done"));
}

#[gpui_kit::test]
async fn a_session_is_opened_beside_another_from_its_menu(cx: &mut TestAppContext) {
    let mut user = User::of(two_at_work(), cx).await;
    user.open("Fix the decoder");
    open_menu(&mut user, "Write the docs");
    user.choose("Open beside");
    assert!(user.sees("Border between two panes"));
}
