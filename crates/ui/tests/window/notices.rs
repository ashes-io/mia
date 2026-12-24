//! What mia tells the desktop while the user is elsewhere.

use std::{sync::Arc, time::Duration};

use gpui_kit::{
    App, AppContext as _, Entity, SystemNotification, TestAppContext, VisualTestContext,
};
use jiff::Timestamp;
use mia_domain::*;
use mia_ui::{Language, Notices};

use crate::{
    sample::{self, CELIA, ago, decision, id, item, session},
    user::User,
};

/// mia with Celia, who is at work on something.
fn quiet() -> Workbench {
    let mut workbench = sample::workbench(Language::English);
    workbench.items = vec![item(18, "Fix <Tabs> & menus", CELIA)];
    workbench.sessions.truncate(1);
    workbench.messages = Default::default();
    workbench
}

/// The same, but so many of her sessions wait for the user.
fn asking(sessions: u128) -> Workbench {
    let mut workbench = quiet();
    for n in 1..=sessions {
        let role = Role::Worker {
            space: sample::space(CELIA),
            item: None,
        };
        let title = format!("Job {n}");
        let state = SessionState::Asking(Dialog::Approval);
        let mut session = session(200 + n, role, &title, state, 0);
        session.since = Timestamp::UNIX_EPOCH;
        workbench.sessions.push(session);
    }
    workbench
}

/// Someone who can look at mia's window, and the notices of that mia.
struct Called<'a> {
    user: User<'a>,
    notices: Entity<Notices>,
}

impl<'a> Called<'a> {
    async fn by(workbench: Workbench, cx: &'a mut TestAppContext) -> Self {
        let user = User::of(workbench.clone(), cx).await;
        let notices = user.cx.new(|_| Notices::new(Arc::new(workbench)));
        Self { user, notices }
    }

    fn looks_at_mia(&mut self) {
        self.user.act(|window, _| window.activate_window());
    }

    fn looks_elsewhere(&mut self) {
        VisualTestContext::from_window(self.user.handle, self.user.cx).deactivate_window();
    }

    fn show(&mut self, workbench: Workbench) {
        let known = Arc::new(workbench);
        self.notices
            .update(self.user.cx, |notices, cx| notices.show(known, cx));
    }

    fn wait(&mut self, seconds: u64) {
        let time = Duration::from_secs(seconds);
        self.user.cx.executor().advance_clock(time);
        self.user.cx.run_until_parked();
    }

    fn told(&self) -> Vec<(String, String)> {
        let shown = self.user.cx.shown_system_notifications();
        let words = |it: SystemNotification| (it.title.to_string(), it.body.to_string());
        shown.into_iter().map(words).collect()
    }
}

fn notice(title: &str, body: &str) -> (String, String) {
    (title.into(), body.into())
}

#[gpui_kit::test]
async fn a_question_calls_the_user_who_is_elsewhere(cx: &mut TestAppContext) {
    let mut called = Called::by(quiet(), cx).await;
    let mut later = quiet();
    let question = decision("Are <Tabs> & menus alike?", &["Yes", "No"]);
    later.items[0].ask(question, ago(0)).unwrap();
    called.show(later);
    called.wait(3);
    // Only the text below the title is markup.
    let expected = notice(
        "Are <Tabs> & menus alike?",
        "Celia  ·  #18 Fix &lt;Tabs> &amp; menus",
    );
    assert_eq!(called.told(), [expected]);

    // It is told once.
    called.wait(120);
    assert_eq!(called.told().len(), 1);
}

#[gpui_kit::test]
async fn a_notice_leads_to_what_it_is_about(cx: &mut TestAppContext) {
    let mut called = Called::by(quiet(), cx).await;
    called.user.show(Ok(asking(1)));
    called.show(asking(1));
    called.wait(3);
    let shown = called.user.cx.shown_system_notifications();
    let goal = |notices: &Notices, _: &App| notices.goal(&shown[0].tag).cloned();
    let goal = called.notices.read_with(called.user.cx, goal).unwrap();
    let content = called.user.window.clone();
    called.user.act(|window, cx| {
        content.update(cx, |content, cx| content.follow(goal, window, cx));
    });
    called.user.pause();
    let kept = called.user.kept("window");
    let kept = kept.expect("the window remembers its tabs");
    let opened: SessionId = id(201);
    assert_eq!(kept["tabs"], serde_json::json!([opened]));
}

#[gpui_kit::test]
async fn work_that_is_done_calls_the_user_for_its_changes(cx: &mut TestAppContext) {
    let mut called = Called::by(quiet(), cx).await;
    let mut later = asking(1);
    let worker = later.sessions.last_mut().unwrap();
    worker.state = SessionState::Idle(Some(Outcome::Completed));
    sample::changes::leave(worker, Extent::default());
    called.show(later);
    called.wait(3);
    let question = "The work is done. What becomes of the changes?";
    assert_eq!(called.told(), [notice(question, "Celia  ·  Job 1")]);
}

#[gpui_kit::test]
async fn many_things_at_once_are_one_notice(cx: &mut TestAppContext) {
    let mut called = Called::by(quiet(), cx).await;
    called.show(asking(3));
    called.wait(1);
    called.show(asking(5));
    called.wait(3);
    let body = "Celia  ·  Job 1\nCelia  ·  Job 2\nCelia  ·  Job 3\nand 2 more";
    assert_eq!(called.told(), [notice("5 things need you", body)]);

    // What comes soon after is told later, and without what has been told.
    called.show(asking(6));
    called.wait(10);
    assert_eq!(called.told().len(), 1);
    called.wait(30);
    let next = notice("Waits for your approval", "Celia  ·  Job 6");
    assert_eq!(called.told()[1..], [next]);
}

#[gpui_kit::test]
async fn nobody_is_called_who_looks_at_mia_or_for_what_is_over(cx: &mut TestAppContext) {
    let mut called = Called::by(quiet(), cx).await;
    called.looks_at_mia();
    called.show(asking(1));
    called.wait(60);
    called.looks_elsewhere();
    called.wait(60);
    // Something else asks, and the user comes to see it before mia has said anything.
    called.show(asking(2));
    called.wait(1);
    called.looks_at_mia();
    called.wait(60);
    called.looks_elsewhere();
    // The next one is content again just as soon.
    called.show(asking(3));
    called.wait(1);
    called.show(asking(2));
    called.wait(60);
    assert_eq!(called.told(), []);
}

#[gpui_kit::test]
async fn a_question_that_comes_just_as_the_user_turns_away_calls_them(cx: &mut TestAppContext) {
    let mut called = Called::by(quiet(), cx).await;
    called.looks_at_mia();
    called.show(asking(1));
    called.looks_elsewhere();
    called.wait(10);
    let expected = notice("Waits for your approval", "Celia  ·  Job 1");
    assert_eq!(called.told(), [expected]);
}

#[gpui_kit::test]
async fn what_goes_well_is_no_reason_to_call(cx: &mut TestAppContext) {
    let mut called = Called::by(quiet(), cx).await;
    let mut later = quiet();
    later.items[0].finish(0, ago(0)).unwrap();
    later.sessions[0].state = SessionState::Idle(Some(Outcome::Completed));
    called.show(later);
    called.wait(60);
    assert_eq!(called.told(), []);
}

#[gpui_kit::test]
async fn nobody_is_called_for_what_they_do_not_want_to_hear_of(cx: &mut TestAppContext) {
    let quietly = |mut workbench: Workbench| {
        let settings = NoticeSettings {
            questions: false,
            ..NoticeSettings::default()
        };
        let settings = serde_json::json!(settings);
        (workbench.settings).insert(NoticeSettings::NAME.into(), settings);
        workbench
    };
    let mut called = Called::by(quiet(), cx).await;
    called.show(quietly(asking(2)));
    called.wait(60);
    assert_eq!(called.told(), []);

    let mut later = asking(1);
    let worker = later.sessions.last_mut().unwrap();
    worker.state = SessionState::Idle(Some(Outcome::Completed));
    sample::changes::leave(worker, Extent::default());
    called.show(quietly(later));
    called.wait(3);
    assert_eq!(called.told().len(), 1);
}
