//! Closing the window and quitting mia.

use gpui_kit::{TestAppContext, VisualTestContext};
use mia_domain::*;
use mia_ui::Language;

use crate::{
    sample::{self, id, session},
    user::User,
};

/// Someone who has these sessions, by their titles, each in a state.
async fn user<'a>(
    sessions: &[(&str, SessionState)],
    language: Language,
    cx: &'a mut TestAppContext,
) -> User<'a> {
    let mut workbench = sample::workbench(language);
    workbench.items.clear();
    workbench.automations.clear();
    let sessions = (100..).zip(sessions);
    workbench.sessions = sessions
        .map(|(n, (title, state))| session(n, Role::Direct, title, state.clone(), 1))
        .collect();
    let memory = serde_json::json!({ "language": language });
    User::who_remembers(memory, workbench, cx).await
}

/// The window is asked to close. Whether it does so at once.
fn close(user: &mut User) -> bool {
    VisualTestContext::from_window(user.handle, user.cx).simulate_close()
}

/// Whether a dialog says this.
fn says(user: &mut User, text: &str) -> bool {
    user.everything().contains(text)
}

fn is_open(user: &mut User) -> bool {
    !user.cx.windows().is_empty()
}

#[gpui_kit::test]
async fn a_window_with_nothing_going_on_closes_at_once(cx: &mut TestAppContext) {
    let idle = [("Fix the parser", SessionState::Idle(None))];
    let mut user = user(&idle, Language::English, cx).await;
    assert!(close(&mut user));
}

#[gpui_kit::test]
async fn whoever_closes_the_window_during_work_is_told_once_that_mia_goes_on(
    cx: &mut TestAppContext,
) {
    let working = [("Fix the parser", SessionState::Working)];
    let mut first = user(&working, Language::English, cx).await;
    assert!(!close(&mut first));
    let told =
        "Without its window too: one session goes on. To get the window back, start mia again.";
    assert!(says(&mut first, told));
    first.press("escape");
    assert!(!says(&mut first, told));
    assert!(is_open(&mut first));

    assert!(!close(&mut first));
    // The keyboard is at the button that closes the window.
    first.press("enter");
    assert!(!is_open(&mut first));
    first.pause();
    let memory = first.kept("window").unwrap();

    let mut workbench = sample::workbench(Language::English);
    workbench.sessions = vec![session(100, Role::Direct, "", SessionState::Working, 1)];
    let mut second = User::who_remembers(memory, workbench, cx).await;
    assert!(close(&mut second));
}

#[gpui_kit::test]
async fn quitting_names_what_it_cuts_off(cx: &mut TestAppContext) {
    let asking = SessionState::Asking(Dialog::Approval);
    let sessions = [
        ("解析器", SessionState::Working),
        ("发版说明", asking),
        ("清理", SessionState::Starting),
        ("文档", SessionState::Unknown),
        ("空闲", SessionState::Idle(None)),
    ];
    let mut user = user(&sessions, Language::Chinese, cx).await;
    user.press("ctrl-q");
    let question = "“解析器”、“发版说明”、“清理”等 4 个会话会中断，下次打开 mia 后可以继续。";
    assert!(says(&mut user, question));
    user.click("继续工作");
    assert!(!says(&mut user, question));
    assert!(!user.backstage.has_quit.get());

    user.press("ctrl-q");
    user.click("退出 mia");
    assert!(user.backstage.has_quit.get());
}

#[gpui_kit::test]
async fn the_palette_quits_too_and_asks_only_if_something_is_at_work(cx: &mut TestAppContext) {
    let sessions = [("Fix the parser", SessionState::Working)];
    let mut user = user(&sessions, Language::English, cx).await;
    user.press("ctrl-k");
    user.type_in("quit");
    user.press("enter");
    let question = "“Fix the parser” is cut off and can go on when mia runs again.";
    assert!(says(&mut user, question));
    user.press("escape");

    let mut idle = sample::workbench(Language::English);
    idle.sessions = vec![session(100, Role::Direct, "", SessionState::Idle(None), 1)];
    let hourly = Plan {
        name: "Every hour".into(),
        wake: Wake::At {
            schedule: Schedule::Every { minutes: 60 },
            grace: Default::default(),
        },
        instructions: String::new(),
        run_in: RunIn::Home,
        precheck: None,
    };
    let (space, now) = (sample::space(sample::CELIA), sample::ago(1));
    idle.automations = vec![Automation::new(id(1), space, hourly, Planner::User, now)];
    user.show(Ok(idle));
    user.press("ctrl-q");
    assert!(!user.sees("Quit in the middle of work?"));
    assert!(user.backstage.has_quit.get());
    // An automation keeps mia going, though nothing is at work.
    assert!(!close(&mut user));
    assert!(user.sees("mia keeps working"));
}
