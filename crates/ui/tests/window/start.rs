//! What the user finds while nothing is open: where to begin.

use gpui_kit::{Role, TestAppContext};
use mia_domain::{
    AgentId, Command, NewSession, PermissionMode, ProjectCommand, Refused, SessionCommand,
    Workbench,
};
use mia_ui::Language;

use crate::{
    sample::{self, id},
    user::User,
};

const WISH: &str = "Two columns for the checkout";

/// mia with the projects of the user, in which nothing has happened yet.
pub fn fresh() -> Workbench {
    Workbench {
        projects: sample::workbench(Language::English).projects,
        ..Workbench::default()
    }
}

/// The session that was begun, and what else was asked for.
pub fn begun(user: &User) -> (NewSession, Vec<Command>) {
    let mut asked = user.asked();
    match asked.remove(0) {
        Command::Session(SessionCommand::Start(session)) => (session, asked),
        other => panic!("a session is begun first, and not {other:#?}"),
    }
}

#[gpui_kit::test]
async fn words_are_enough_to_begin(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    // The field has the keyboard.
    user.type_in(WISH);
    user.press("enter");
    let (session, then) = begun(&user);
    assert_eq!(session.project, id(1));
    assert_eq!(session.agent.agent, AgentId("claude".into()));
    assert_eq!(
        (session.mode, session.permission),
        (None, PermissionMode::Ask)
    );
    let say = SessionCommand::Say {
        session: session.id,
        words: WISH.into(),
        steer: false,
    };
    assert_eq!(then, [say.into()]);
}

#[gpui_kit::test]
async fn nothing_begins_without_words(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.type_in("  ");
    user.press("enter");
    user.click("Begin");
    assert_eq!(user.asked(), []);
}

#[gpui_kit::test]
async fn another_agent_can_do_it(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.resize(1400., 1600.);
    user.type_in(WISH);
    user.click("Claude Code, Asks first");
    user.click("Codex, 0.180.0");
    user.click("Edits files freely, Asks only before it runs a command");
    user.click("Begin");
    let (session, _) = begun(&user);
    assert_eq!(session.agent.agent, AgentId("codex".into()));
    assert_eq!(session.permission, PermissionMode::AcceptEdits);
}

#[gpui_kit::test]
async fn words_stay_when_the_session_does_not_begin(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.type_in(WISH);
    user.backstage.refuses.replace(Some(Refused::Gone));
    user.press("enter");
    user.backstage.refuses.take();
    let before = user.asked().len();
    user.press("enter");
    let said = user.asked().split_off(before);
    assert!(
        matches!(&said[..], [_, Command::Session(SessionCommand::Say { words, .. })] if words.text == WISH),
        "{said:#?}"
    );
}

#[gpui_kit::test]
async fn a_folder_has_to_be_there_and_trusted_first(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.type_in(WISH);
    user.press("enter");
    assert_eq!(user.asked(), []);
    user.click("Add a project");
    assert!(user.names(Role::Heading).contains(&"Projects".into()));

    // What was written has waited.
    let mut workbench = fresh();
    workbench.projects.truncate(1);
    workbench.projects[0].trusted = false;
    user.show(Ok(workbench.clone()));
    user.click("Back to the sessions");
    user.click("Begin");
    assert_eq!(user.asked(), []);
    user.click("Trust this project");
    let trust = ProjectCommand::Trust {
        project: id(1),
        trusted: true,
    };
    assert_eq!(user.asked(), [trust.into()]);
    workbench.projects[0].trusted = true;
    user.show(Ok(workbench));
    user.click("Begin");
    assert_eq!(user.asked().len(), 3);
}

#[gpui_kit::test]
async fn a_template_leads_to_a_new_bot_that_begins_with_it(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.resize(1400., 1600.);
    // Another one was looked at before.
    user.click("New bot");
    user.click("Back to the sessions");
    let reviewer = "Reviewer, Reads every change before it goes in, and says what has to be \
                    different., Weekdays at 09:00";
    user.click(reviewer);
    user.type_in("Rowan");
    assert!(user.sees("Create Rowan"));
    assert!(user.sees("Open pull requests"));
}
