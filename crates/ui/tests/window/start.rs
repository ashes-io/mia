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

#[gpui_kit::test]
async fn new_bot_joins_trusted_project_and_refreshes_unmodified_template_fields_on_language_switch(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use mia_domain::{BotCommand, Role as SessionRole, Session, Space};

    let mut user = User::of(fresh(), cx).await;
    user.resize(1400., 2200.);
    user.click("New bot");

    // Trusted projects are checked by default under Projects; untrusted projects are excluded.
    assert_eq!(
        user.see(|window| window.within("details").find_by_label("shop-web").checked()),
        Some(true)
    );
    assert!(user.see(|window| {
        window
            .within("details")
            .find_all_by_label("stream-kit")
            .is_empty()
    }));
    user.click_in("details", "shop-web");
    assert_eq!(
        user.see(|window| window.within("details").find_by_label("shop-web").checked()),
        Some(false)
    );
    user.click_in("details", "shop-web");
    assert_eq!(
        user.see(|window| window.within("details").find_by_label("shop-web").checked()),
        Some(true)
    );

    // Switching UI language updates unmodified template Position and Job fields live.
    assert_eq!(user.find("Position").value(), Some("Engineer"));
    user.act(|_, cx| mia_ui::choose_language(Some(Language::ZH_HANS), cx));
    assert_eq!(user.find("职位").value(), Some("工程师"));
    assert_eq!(
        user.find("职责").value(),
        Some("实现功能、修复问题，交付可合并的改动。")
    );
    user.act(|_, cx| mia_ui::choose_language(Some(Language::EN), cx));
    assert_eq!(user.find("Position").value(), Some("Engineer"));

    // Editing Identity reveals "Edited · Reset to template", which restores the template identity.
    user.click("Change");
    user.press("ctrl-a");
    user.type_in("You only write poems.");
    assert!(user.sees("Edited · Reset to template"));
    user.click("Edited · Reset to template");
    assert!(!user.sees("Edited · Reset to template"));

    // Creating the bot joins shop-web and opens its project Home directly.
    user.click("Name");
    user.type_in("Rowan");
    user.click("Create Rowan");

    let asked = user.asked();
    let [Command::Bot(BotCommand::Create { bot, identity })] = &asked[..] else {
        panic!("expected BotCommand::Create first, got {asked:#?}");
    };
    assert!(
        identity.starts_with("You turn a wish into finished code"),
        "expected reset template identity, got {identity:?}"
    );
    let bot = bot.clone();

    let mut workbench = fresh();
    let without_project = Session::new(
        id(901),
        SessionRole::Home(Space::without_project(bot.id)),
        bot.agent.clone(),
        sample::ago(0),
    );
    workbench.bots.push(bot.clone());
    workbench.sessions.push(without_project);
    user.backstage.sent.borrow_mut().clear();
    user.show(Ok(workbench.clone()));

    assert_eq!(
        user.asked(),
        [BotCommand::Join {
            bot: bot.id,
            project: id(1)
        }
        .into()]
    );

    let mut project_home = Session::new(
        id(902),
        SessionRole::Home(Space::in_project(bot.id, id(1))),
        bot.agent.clone(),
        sample::ago(0),
    );
    project_home.project = Some(id(1));
    workbench.sessions.push(project_home);
    user.show(Ok(workbench));

    assert!(user.sees("Rowan (Engineer)"));
    assert!(user.sees("shop-web, Waits for your first word, now"));
}

#[gpui_kit::test]
async fn creating_a_default_team_from_start_creates_six_gender_matched_bots_and_opens_lead(
    cx: &mut TestAppContext,
) {
    use mia_domain::{
        BotCommand, Character, Duty, Gender, Role as SessionRole, Session, Space, TeamSettings, Who,
    };
    use std::collections::HashSet;

    let mut user = User::of(fresh(), cx).await;
    user.resize(1400., 1600.);

    // Both the Start page and the empty side column offer one-click default team creation.
    let hold = user.backstage.hold_next();
    user.click_in("start", "Create default team");
    // A second click while creation is in flight is ignored.
    user.click_in("of-bots", "Create default team");
    hold.send_blocking(Ok(())).unwrap();
    user.cx.run_until_parked();

    let asked = user.asked();
    assert_eq!(
        asked.len(),
        12,
        "expected 6 Creates + 6 Joins, got {asked:#?}"
    );

    let male_names: HashSet<_> = Language::EN.given_names(Gender::Male).collect();
    let female_names: HashSet<_> = Language::EN.given_names(Gender::Female).collect();
    let mut created_bots = Vec::new();
    let mut seen_names = HashSet::new();
    let mut seen_portraits = HashSet::new();

    for pair in asked.as_chunks::<2>().0 {
        let [
            Command::Bot(BotCommand::Create { bot, identity }),
            Command::Bot(BotCommand::Join {
                bot: joined_bot,
                project,
            }),
        ] = pair
        else {
            panic!("expected Create + Join pair, got {pair:#?}");
        };
        assert_eq!(bot.id, *joined_bot);
        assert_eq!(*project, id(1));
        assert!(identity.is_ascii() && !identity.trim().is_empty());
        let mia_domain::Portrait::Drawn(Character::Person(person)) = bot.portrait else {
            panic!("expected Person portrait, got {:?}", bot.portrait);
        };
        match person.gender() {
            Gender::Male => assert!(
                male_names.contains(bot.name.as_str()),
                "male portrait {:?} paired with non-male name {}",
                person,
                bot.name
            ),
            Gender::Female => assert!(
                female_names.contains(bot.name.as_str()),
                "female portrait {:?} paired with non-female name {}",
                person,
                bot.name
            ),
        }
        assert!(seen_names.insert(bot.name.clone()));
        assert!(seen_portraits.insert(bot.portrait));
        created_bots.push(bot.clone());
    }

    let teams: TeamSettings =
        serde_json::from_value(user.kept(TeamSettings::NAME).unwrap()).unwrap();
    assert_eq!(teams.teams.len(), 1);
    let team = &teams.teams[0];
    assert_eq!(team.name, "Default team");
    assert_eq!(teams.usual, Some(team.id));
    assert_eq!(team.rows.len(), 6);
    for ((idx, duty), bot) in Duty::OWN.into_iter().enumerate().zip(&created_bots) {
        let row = &team.rows[idx];
        assert_eq!(row.duty, duty);
        assert!(row.elsewhere);
        assert_eq!(row.entries, [Who::Bot(bot.id).into(), Who::AsTheBot.into()]);
        let expected_agent = match duty {
            Duty::Review | Duty::Challenge | Duty::Audit => "codex",
            _ => "claude",
        };
        assert_eq!(bot.agent.agent.0, expected_agent);
    }

    // Once the service reports the new bots and their Homes, Mia opens the Lead bot's Home.
    let mut workbench = fresh();
    for (idx, bot) in created_bots.iter().enumerate() {
        let mut home = Session::new(
            id(910 + idx as u128),
            SessionRole::Home(Space::in_project(bot.id, id(1))),
            bot.agent.clone(),
            sample::ago(0),
        );
        home.project = Some(id(1));
        workbench.bots.push(bot.clone());
        workbench.sessions.push(home);
    }
    user.show(Ok(workbench));
    let lead = &created_bots[0];
    assert!(user.sees(&format!("{} ({})", lead.name, lead.position)));
    assert!(user.sees("shop-web, Waits for your first word, now"));
}

#[gpui_kit::test]
async fn command_palette_creates_localized_default_teams_and_numbers_duplicates(
    cx: &mut TestAppContext,
) {
    use mia_domain::{BotCommand, Character, Gender, TeamSettings};
    use std::collections::HashSet;

    let mut user = User::of(Workbench::default(), cx).await;
    user.act(|_, cx| mia_ui::choose_language(Some(Language::ZH_HANS), cx));

    user.open("一键创建默认团队");
    user.wait(|user| user.kept(TeamSettings::NAME).is_some());

    let male_names: HashSet<_> = Language::ZH_HANS.given_names(Gender::Male).collect();
    let female_names: HashSet<_> = Language::ZH_HANS.given_names(Gender::Female).collect();
    let asked = user.asked();
    assert_eq!(asked.len(), 6);
    for cmd in &asked {
        let Command::Bot(BotCommand::Create { bot, identity }) = cmd else {
            panic!("expected BotCommand::Create, got {cmd:#?}");
        };
        assert!(identity.is_ascii() && !identity.trim().is_empty());
        let mia_domain::Portrait::Drawn(Character::Person(person)) = bot.portrait else {
            panic!("expected Person portrait");
        };
        match person.gender() {
            Gender::Male => assert!(male_names.contains(bot.name.as_str())),
            Gender::Female => assert!(female_names.contains(bot.name.as_str())),
        }
    }
    let first_teams: TeamSettings =
        serde_json::from_value(user.kept(TeamSettings::NAME).unwrap()).unwrap();
    assert_eq!(first_teams.teams[0].name, "默认团队");

    // Creating another default team numbers the new team name cleanly.
    let mut wb = Workbench::default();
    wb.settings.insert(
        TeamSettings::NAME.into(),
        serde_json::to_value(&first_teams).unwrap(),
    );
    user.show(Ok(wb));
    user.open("一键创建默认团队");
    user.wait(|user| {
        let teams: TeamSettings =
            serde_json::from_value(user.kept(TeamSettings::NAME).unwrap()).unwrap();
        teams.teams.len() == 2
    });
    let second_teams: TeamSettings =
        serde_json::from_value(user.kept(TeamSettings::NAME).unwrap()).unwrap();
    assert_eq!(second_teams.teams[1].name, "默认团队 2");
}
