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
        projects: sample::workbench(Language::EN).projects,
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
    let buttons = user.names(Role::Button);
    let named = |prefix: &str| {
        buttons
            .iter()
            .find(|name| name.starts_with(prefix))
            .expect(prefix)
            .clone()
    };
    let begin = user.find("Begin").bounds();
    let engineer = user.find(&named("Engineer,")).bounds();
    let docs = user.find(&named("Docs keeper,")).bounds();
    let release = user.find(&named("Release manager,")).bounds();
    let sorter = user.find(&named("Issue sorter,")).bounds();
    assert!(
        engineer.top() - begin.bottom() >= gpui_kit::px(60.),
        "templates should clear the composer field shadow: begin={begin:?}, engineer={engineer:?}"
    );
    assert!(
        (engineer.top() - docs.top()).abs() < gpui_kit::px(2.)
            && release.top() > engineer.bottom()
            && (release.top() - sorter.top()).abs() < gpui_kit::px(2.),
        "start templates should form a balanced 3 + 2 grid: engineer={engineer:?}, docs={docs:?}, release={release:?}, sorter={sorter:?}"
    );
    let reviewer = "Reviewer, Reads every change before it goes in, and says what has to be \
                    different., Weekdays at 09:00";
    user.click(reviewer);
    user.type_in("Rowan");
    assert!(user.sees("Create Rowan"));
    assert!(user.sees("Open pull requests"));
}

#[gpui_kit::test]
async fn first_start_lets_the_user_connect_to_another_computer_or_work_here(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.backstage
        .expected_pairing_code
        .replace(Some("mia1-valid-code".into()));
    assert!(user.sees("Work on this computer"));
    assert!(user.sees("Connect to another computer"));

    user.click("Connect to another computer");
    user.type_in("mia1-wrong");
    user.click("Connect");
    assert_eq!(
        user.names(Role::Alert),
        ["the pairing code was rejected, expired, or used already"]
    );

    user.fill("Pairing code", "mia1-valid-code");
    user.click("Connect");
    assert_eq!(
        user.backstage
            .remote_line
            .borrow()
            .as_ref()
            .map(|l| l.service_name.as_str()),
        Some("studio.example")
    );
}

#[gpui_kit::test]
async fn remote_window_shows_whose_machine_it_is_what_waits_and_browses_service_folders(
    cx: &mut TestAppContext,
) {
    use mia_domain::{FolderEntry, RemoteLine};
    use mia_ui::Away;
    use std::path::PathBuf;

    let mut user = User::of(fresh(), cx).await;
    user.backstage.remote_line.replace(Some(RemoteLine {
        device_id: uuid::Uuid::from_u128(77).into(),
        service_name: "studio.example".into(),
        address: "198.51.100.12:7443".into(),
    }));
    user.backstage.remote_folders.borrow_mut().insert(
        PathBuf::from("/srv/projects"),
        vec![FolderEntry {
            name: "orbit".into(),
            path: PathBuf::from("/srv/projects/orbit"),
            is_dir: true,
            is_executable: false,
        }],
    );
    user.backstage
        .remote_folders
        .borrow_mut()
        .insert(PathBuf::from("/srv/projects/orbit"), Vec::new());

    user.show(Ok(fresh()));
    assert!(user.everything().contains("studio.example"));

    // Losing the line shows whose machine is out of reach and how many items wait.
    user.backstage.waiting.set(2);
    user.miss_service(Some(Away::Returning));
    assert!(
        user.everything()
            .contains("Connection to studio.example lost — reconnecting (2 waiting)…")
    );

    user.backstage.waiting.set(0);
    user.miss_service(None);

    // Choosing a project folder browses folders on the service's computer.
    user.click("shop-web");
    user.click("Choose…");
    assert!(user.everything().contains("orbit"));
    user.click_in("remote-picker", "Path of the folder");
    user.press("ctrl-a");
    user.type_in("/srv/missing");
    user.press("enter");
    let shown = user.everything();
    assert!(shown.contains("this is not a folder"), "{shown}");
    user.act(|_, cx| mia_ui::choose_language(Some(Language::ZH_HANS), cx));
    assert!(!user.everything().contains("this is not a folder"));
    user.act(|_, cx| mia_ui::choose_language(Some(Language::EN), cx));
    user.click("orbit");
    user.click("Choose this folder");
    assert_eq!(
        user.asked(),
        [ProjectCommand::Add(PathBuf::from("/srv/projects/orbit")).into()]
    );
}
