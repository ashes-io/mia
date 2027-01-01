//! What the user finds while nothing is open: choose a project and an optional task work mode,
//! write what to build, and press Enter to start an isolated task session.

use std::path::PathBuf;

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use mia_domain::{
    AgentChoice, AgentId, AgentPreferences, AgentSettings, Command, FolderEntry, Formation,
    Obstacle, PermissionMode, ProjectCommand, Refused, RemoteLine, Selection, Session, SessionId,
    SessionState, Setup, Space, WishedMission, Words, Workbench,
};
use mia_ui::{Away, Language};

use crate::{
    sample::{self, Backstage, id},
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

fn started_session(commands: &[Command]) -> Option<(SessionId, mia_domain::ProjectId, Words)> {
    commands.iter().rev().find_map(|command| match command {
        Command::Project(ProjectCommand::StartSession {
            id, project, words, ..
        }) => Some((*id, *project, words.clone())),
        _ => None,
    })
}

fn attach_started_session(
    user: &mut User<'_>,
    session_id: SessionId,
    project: mia_domain::ProjectId,
    title: &str,
) {
    let mut workbench = user.workbench();
    let bot_id = sample::id(sample::CELIA);
    if workbench.bot(bot_id).is_none() {
        workbench.bots = sample::workbench(Language::EN).bots;
    }
    let mut session = Session::new(
        session_id,
        mia_domain::Role::Home(Space::in_project(bot_id, project)),
        workbench.bots[0].agent.clone(),
        sample::ago(0),
    );
    session.project = Some(project);
    session.title = title.into();
    session.state = SessionState::Working;
    workbench.sessions.push(session);
    user.show(Ok(workbench));
}

#[gpui_kit::test]
async fn words_are_enough_to_begin(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    // Pressing Enter sends StartSession for a fresh isolated session and opens it once it arrives.
    user.type_in(WISH);
    user.press("enter");
    let (session_id, project, words) = started_session(&user.asked()).expect("StartSession sent");
    assert_eq!(project, id(1));
    assert_eq!(words, WISH.into());

    // Before the new session arrives, Start does not jump into the project's Room.
    assert!(!user.sees("Ready in shop-web"));

    attach_started_session(&mut user, session_id, project, WISH);
    assert!(!user.sees("What is to be done"));
    assert!(user.sees("Message"));
    assert!(!user.sees("Ready in shop-web"));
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
async fn a_work_mode_can_be_chosen_for_the_task_and_templates_are_one_click_away(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(fresh(), cx).await;
    user.resize(1400., 1200.);

    // Built-in specialist role pills stand below the start field, and Manage role templates leads
    // directly to Settings -> Bot templates.
    assert!(
        user.everything()
            .contains("18 specialist roles, brought in as needed")
    );
    for role in [
        "Tech lead",
        "Architect",
        "Researcher",
        "Frontend engineer",
        "Backend engineer",
        "Reviewer",
    ] {
        assert!(user.everything().contains(role), "missing role pill {role}");
    }
    user.click("Manage role templates");
    assert!(user.sees("New template"));
    user.click("Leave the settings");

    user.click("What is to be done");
    user.type_in(WISH);
    user.click("How it works: Auto");
    user.click("Swarm");
    user.click("Begin");
    let (_, project, words) = started_session(&user.asked()).expect("StartSession sent");
    assert_eq!(project, id(1));
    assert_eq!(
        words,
        Words {
            text: WISH.into(),
            wish: Some(WishedMission {
                formation: Formation::Swarm,
                team: None,
            }),
            ..Words::default()
        }
    );
}

#[gpui_kit::test]
async fn words_stay_when_the_task_cannot_be_sent(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.type_in(WISH);
    user.backstage.refuses.replace(Some(Refused::Gone));
    user.press("enter");
    user.backstage.refuses.take();
    let before = user.asked().len();
    user.press("enter");
    let said = user.asked().split_off(before);
    assert!(
        matches!(
            &said[..],
            [Command::Project(ProjectCommand::StartSession { words, .. })] if words.text == WISH
        ),
        "{said:#?}"
    );
}

#[gpui_kit::test]
async fn a_folder_has_to_be_there_and_trusted_first(cx: &mut TestAppContext) {
    let mut user = User::of(Workbench::default(), cx).await;
    user.type_in(WISH);
    user.press("enter");
    assert_eq!(user.asked(), []);
    user.click_in("start", "Add a project");
    user.picks_folder("/srv/projects/shop-web");
    let add = ProjectCommand::Add("/srv/projects/shop-web".into());
    assert_eq!(user.asked(), [add.clone().into()]);

    // What was written has waited.
    let mut workbench = fresh();
    workbench.projects.truncate(1);
    workbench.projects[0].trusted = false;
    user.show(Ok(workbench.clone()));
    user.click("Begin");
    assert_eq!(user.asked(), [add.clone().into()]);
    user.click("Trust this project");
    let trust = ProjectCommand::Trust {
        project: id(1),
        trusted: true,
    };
    assert_eq!(user.asked(), [add.into(), trust.into()]);
    workbench.projects[0].trusted = true;
    user.show(Ok(workbench));
    user.click("Begin");
    let asked = user.asked();
    assert!(
        matches!(
            &asked[2..],
            [Command::Project(ProjectCommand::StartSession { project, words, .. })]
                if *project == id(1) && *words == WISH.into()
        ),
        "{asked:#?}"
    );
}

impl User<'_> {
    /// Answers the system's dialog.
    fn picks_folder(&mut self, path: &str) {
        let path = PathBuf::from(path);
        let mut folders = self.backstage.remote_folders.borrow_mut();
        folders.insert(path.clone(), Vec::new());
        drop(folders);
        (self.cx).simulate_path_prompt_response(|_| Some(vec![path]));
        self.cx.run_until_parked();
    }
}

/// What the last task is run with, if the user has said so.
fn chosen_setup(commands: &[Command]) -> Option<Setup> {
    let Some(Command::Project(ProjectCommand::StartSession { setup, .. })) = commands.last() else {
        panic!("{commands:#?}");
    };
    setup.clone()
}

#[gpui_kit::test]
async fn another_project_is_chosen_as_soon_as_it_is_added(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.click("Project");
    user.click("Add a project…");
    user.picks_folder("/srv/projects/orbit");
    let path = PathBuf::from("/srv/projects/orbit");
    assert_eq!(user.asked(), [ProjectCommand::Add(path.clone()).into()]);

    let mut workbench = fresh();
    let mut orbit = workbench.projects[0].clone();
    (orbit.id, orbit.name, orbit.path) = (id(77), "orbit".into(), path);
    workbench.projects.push(orbit);
    user.show(Ok(workbench));
    user.click("What is to be done");
    user.type_in(WISH);
    user.press("enter");
    let (_, project, _) = started_session(&user.asked()).unwrap();
    assert_eq!(project, id(77));
}

#[gpui_kit::test]
async fn a_task_is_never_run_by_the_shell(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.type_in("!important: mend the cart");
    user.press("enter");
    let (_, _, words) = started_session(&user.asked()).unwrap();
    assert_eq!(words, "!important: mend the cart".into());
}

#[gpui_kit::test]
async fn the_agent_and_what_it_may_do_are_chosen_in_the_field(cx: &mut TestAppContext) {
    let mut user = User::of(fresh(), cx).await;
    user.resize(1400., 1200.);
    user.type_in(WISH);
    user.press("enter");
    assert_eq!(chosen_setup(&user.asked()), None);

    user.click("Model: Claude Code");
    user.click("Codex, 0.180.0");
    user.press("escape");
    user.click("Permission: Asks first");
    user.click("Full access");
    let codex = Setup {
        agent: AgentChoice {
            agent: AgentId("codex".into()),
            selection: Selection::default(),
        },
        mode: None,
        permission: PermissionMode::FullAccess,
    };
    // It stays for the tasks that follow.
    for _ in 0..2 {
        user.click("What is to be done");
        user.type_in(WISH);
        user.press("enter");
        assert_eq!(chosen_setup(&user.asked()), Some(codex.clone()));
    }
}

/// As somebody begins who has blocked these agents.
fn without(agents: &[&str]) -> Workbench {
    let mut workbench = fresh();
    let blocked = AgentPreferences {
        blocked: true,
        ..AgentPreferences::default()
    };
    let settings = AgentSettings {
        // It was the usual one before.
        default: Some(AgentId("claude".into())),
        agents: (agents.iter())
            .map(|id| (AgentId((*id).into()), blocked.clone()))
            .collect(),
        ..AgentSettings::default()
    };
    let settings = serde_json::to_value(settings).unwrap();
    workbench
        .settings
        .insert(AgentSettings::NAME.into(), settings);
    workbench
}

#[gpui_kit::test]
async fn a_task_is_given_to_no_agent_that_is_blocked(cx: &mut TestAppContext) {
    let mut user = User::of(without(&["claude"]), cx).await;
    user.resize(1400., 1200.);
    user.click("Model: Codex");
    assert!(user.sees("Codex, 0.180.0") && !user.sees("Claude Code, 2.1.357"));
    user.press("escape");
    user.click("What is to be done");
    user.type_in(WISH);
    user.press("enter");
    assert!(started_session(&user.asked()).is_some());
}

#[gpui_kit::test]
async fn whoever_has_blocked_every_agent_is_led_to_them(cx: &mut TestAppContext) {
    let all = ["claude", "codex", "pi"];
    let mut user = User::of(without(&all), cx).await;
    user.type_in(WISH);
    user.press("enter");
    assert_eq!(user.asked(), []);
    assert!(user.sees("You have blocked every agent, so nothing can begin."));
    user.click("Choose agents");
    assert!(user.sees("Claude Code, claude, Blocked"));
}

#[gpui_kit::test]
async fn whoever_has_no_agent_learns_how_to_get_one(cx: &mut TestAppContext) {
    let backstage = Backstage::default();
    let there: Vec<_> = (backstage.agents.borrow_mut().iter_mut())
        .map(|agent| {
            let missing = Obstacle::NotInstalled(agent.profile.id.0.clone());
            std::mem::replace(&mut agent.found, Err(missing))
        })
        .collect();
    let mut user = User::with(Ok(fresh().into()), backstage, cx).await;
    user.type_in(WISH);
    user.press("enter");
    assert_eq!(user.asked(), []);
    for agent in ["Claude Code", "Codex", "Pi"] {
        assert!(user.sees(&format!("How to install {agent}")), "{agent}");
    }

    for (agent, found) in user.backstage.agents.borrow_mut().iter_mut().zip(there) {
        agent.found = found;
    }
    user.click("Look again");
    assert!(!user.sees("How to install Codex"));
    user.click("Begin");
    assert!(started_session(&user.asked()).is_some());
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
        ["The pairing code was rejected, expired, or used already."]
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
    user.click("Add a project");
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

#[gpui_kit::test]
async fn new_session_and_closing_the_last_pane_open_the_start_page(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::EN);
    workbench.projects[1].trusted = true;
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 900.);

    // Open a session so there is an active pane behind the Start page.
    user.open("Review pull request 214");
    user.press("ctrl-k");
    user.type_in("start page");
    user.press("enter");
    assert!(user.sees("What is to be done"));
    assert!(!user.sees("Work on this computer"));
    assert!(!user.sees("Connect to another computer"));

    // Escape returns to the open pane when the window is not empty.
    user.press("escape");
    assert!(user.see(|window| window.try_find("stage")).is_some());
    assert!(!user.sees("What is to be done"));

    // Direct session… on Start opens the raw Role::Direct dialog.
    user.open("New session");
    user.click("Direct session…");
    assert!(user.sees("Start the session"));
    user.press("escape");

    // Submitting a wish from Start starts an isolated session and opens it when it arrives.
    user.click("What is to be done");
    user.type_in(WISH);
    user.press("enter");
    let (session_id, project, words) = started_session(&user.asked()).expect("StartSession sent");
    assert_eq!(project, id(1));
    assert_eq!(words, WISH.into());
    attach_started_session(&mut user, session_id, project, WISH);
    assert!(!user.sees("What is to be done"));
    assert!(user.sees("Message"));

    // Closing the last pane lands directly back on the Start page.
    user.press("ctrl-shift-w");
    assert!(user.sees("What is to be done"));
    assert!(!user.sees("No session open"));

    // Clicking New session on a non-first project in Projects preselects that project on Start.
    user.click_in("column", "Add a project");
    user.act(|window, cx| {
        let project = gpui_kit::ElementId::Uuid(uuid::Uuid::from_u128(2));
        window
            .within("projects")
            .within(project)
            .click("new-session", cx);
    });
    assert!(user.sees("What is to be done"));
    user.click("What is to be done");
    user.type_in(WISH);
    user.press("enter");
    let (_, project, words) = started_session(&user.asked()).expect("StartSession sent");
    assert_eq!(project, id(2));
    assert_eq!(words, WISH.into());
}

#[gpui_kit::test]
async fn palette_finds_start_page_in_chinese(cx: &mut TestAppContext) {
    let mut workbench = sample::workbench(Language::ZH_HANS);
    workbench.items.clear();
    let mut user = User::with(
        Ok(std::sync::Arc::new(workbench)),
        sample::Backstage::default(),
        cx,
    )
    .await;
    user.act(|_, cx| mia_ui::choose_language(Some(Language::ZH_HANS), cx));
    user.press("ctrl-k");
    user.type_in("初始");
    user.press("enter");
    assert!(user.sees("要做的事"));
    assert!(user.sees("直连会话…"));
}

#[gpui_kit::test]
async fn clicking_a_trusted_project_or_its_new_session_button_opens_start_preselected_and_ctrl_click_opens_room_beside(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{Modifiers, MouseButton};

    let mut workbench = sample::workbench(Language::EN);
    workbench.projects[1].trusted = true;
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 900.);

    // Start from an open session pane.
    user.open("Review pull request 214");
    assert!(!user.sees("What is to be done"));

    // Normal click on a trusted project opens Start preselected to that project (never Room)
    // and marks that project row selected in the side column.
    user.click_in("column", "stream-kit");
    assert!(user.sees("What is to be done"));
    assert_eq!(
        user.see(|w| w.within("column").find_by_label("stream-kit").selected()),
        Some(true)
    );
    assert_eq!(
        user.see(|w| w.within("column").find_by_label("shop-web").selected()),
        Some(false)
    );

    // Opening Direct session… from Start inherits that preselected project.
    user.click("Direct session…");
    assert!(user.sees("Start the session"));
    user.click("Start the session");
    assert!(
        matches!(
            user.asked().last(),
            Some(Command::Session(mia_domain::SessionCommand::Start(new))) if new.project == id(2)
        ),
        "expected Direct session… to preselect stream-kit: {:?}",
        user.asked()
    );

    // Clicking another trusted project while already on Start switches the selected project at once
    // and keeps keyboard focus in the wish field.
    user.click_in("column", "shop-web");
    assert!(user.sees("What is to be done"));
    user.type_in(WISH);
    user.press("enter");
    let (_, project, words) = started_session(&user.asked()).expect("StartSession sent");
    assert_eq!(project, id(1));
    assert_eq!(words, WISH.into());

    // Clicking the sibling new-session icon button right after a project's name also opens Start
    // preselected to that project.
    user.click_in("column", "New session in stream-kit");
    assert!(user.sees("What is to be done"));
    user.type_in(WISH);
    user.press("enter");
    let (stream_session, project, words) =
        started_session(&user.asked()).expect("StartSession sent");
    assert_eq!(project, id(2));
    assert_eq!(words, WISH.into());
    attach_started_session(&mut user, stream_session, id(2), "Stream task");

    // Ctrl+click on a trusted project opens its unified Room beside the active pane.
    let shop = user.place_in("column", "shop-web");
    user.click_at_holding(Modifiers::control(), shop);
    let panes: Vec<String> = user.see(|window| {
        window
            .within("stage")
            .find_all_by_role(Role::Group)
            .into_iter()
            .filter(|it| {
                it.path()
                    .last()
                    .is_some_and(|id| id.to_string().starts_with("pane"))
            })
            .filter_map(|it| it.label().map(str::to_owned))
            .collect()
    });
    assert_eq!(panes.len(), 2, "{panes:?}");
    assert_eq!(panes[1], "shop-web");

    // Right-clicking a trusted project row offers both New session and Open project room.
    user.click_in("column", "New session in shop-web");
    assert!(user.sees("What is to be done"));
    let stream_kit = user.place_in("column", "stream-kit");
    user.click_at(MouseButton::Right, stream_kit);
    user.choose("Open project room");
    assert!(!user.sees("What is to be done"));
    assert!(user.sees("Ready in stream-kit"));
}
