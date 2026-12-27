//! The unified room of a trusted project: task submission with work mode and @-mentions, active
//! auto-generated roles, folded background collaboration, completed local merges, and inline
//! decisions.

use std::sync::Arc;

use gpui_kit::{Role as AriaRole, TestAppContext, test::TestWindowExt as _};
use mia_domain::*;
use mia_ui::Language;

use crate::{
    sample::{self, Backstage, Script, id, says, user as user_entry},
    user::User,
};

fn open_panes(user: &mut User) -> Vec<String> {
    user.see(|window| {
        window
            .within("stage")
            .find_all_by_role(AriaRole::Group)
            .into_iter()
            .filter(|it| {
                it.path()
                    .last()
                    .is_some_and(|id| id.to_string().starts_with("pane"))
            })
            .filter_map(|it| it.label().map(str::to_owned))
            .collect()
    })
}

fn column_buttons(user: &mut User) -> Vec<String> {
    user.see(|window| {
        window
            .within("column")
            .find_all_by_role(AriaRole::Button)
            .into_iter()
            .filter_map(|it| it.label().map(str::to_owned))
            .collect()
    })
}

#[gpui_kit::test]
async fn clicking_a_trusted_project_opens_its_room_and_lists_active_auto_generated_roles(
    cx: &mut TestAppContext,
) {
    let repo = tempfile::tempdir().unwrap();
    let git_dir = repo.path().join(".git");
    std::fs::create_dir(&git_dir).unwrap();
    std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/feat/room\n").unwrap();

    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        ..Workbench::default()
    };
    workbench.projects[0].path = repo.path().to_path_buf();

    let mut frontend = sample::session(701, Role::Direct, "Wenning", SessionState::Working, 4);
    frontend.portrait = Some(Portrait::Drawn(Character::Person(Person::Astronaut)));
    frontend.position = Some("Frontend engineer".into());
    frontend.template = Some("frontend-engineer".into());

    let mut reviewer = sample::session(702, Role::Direct, "Shenmo", SessionState::Working, 2);
    reviewer.portrait = Some(Portrait::Drawn(Character::Person(Person::Elder)));
    reviewer.position = Some("Reviewer".into());
    reviewer.template = Some("reviewer".into());
    workbench.sessions = vec![frontend, reviewer];

    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 960.);

    // Active auto-generated roles stand right beneath shop-web in the sidebar with Name (Position).
    let rows = column_buttons(&mut user);
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Wenning (Frontend engineer), Working")),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Shenmo (Reviewer), Working")),
        "{rows:#?}"
    );

    // Clicking the trusted project opens its unified Project Room.
    user.click_in("column", "shop-web");
    assert_eq!(open_panes(&mut user), ["shop-web"]);
    assert!(user.sees("feat/room"));
    assert!(user.sees("2 roles collaborating"));

    // Header quick action opens Bot templates directly.
    user.click_in("header", "Bot templates");
    assert!(user.sees("New template"));
}

#[gpui_kit::test]
async fn project_room_dispatches_tasks_with_work_mode_and_completes_template_and_active_role_mentions(
    cx: &mut TestAppContext,
) {
    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        ..Workbench::default()
    };
    let custom_settings = TemplateSettings {
        custom: vec![BotTemplate {
            id: "custom-db-tuner".into(),
            position: "Database Tuner".into(),
            duty: Duty::Build,
            job: "Optimizes slow SQL queries and indexes.".into(),
            identity: "You tune database queries carefully.".into(),
            agent: None,
            builtin: false,
        }],
        agents: Default::default(),
        language: None,
    };
    workbench.settings.insert(
        TemplateSettings::NAME.into(),
        serde_json::to_value(custom_settings).unwrap(),
    );
    let mut active_bot = sample::session(710, Role::Direct, "Aria", SessionState::Working, 3);
    active_bot.portrait = Some(Portrait::Drawn(Character::Person(Person::Chef)));
    active_bot.position = Some("Architect".into());
    active_bot.template = Some("architect".into());
    workbench.sessions.push(active_bot);

    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 960.);
    user.click_in("column", "shop-web");

    // Typing @ offers built-in templates, custom templates, and active auto-generated roles.
    user.click("Message");
    user.type_in("@");
    let options = user.names(AriaRole::ListBoxOption);
    for expected in [
        "Frontend engineer",
        "Security auditor",
        "Database Tuner",
        "Aria",
    ] {
        assert!(
            options.iter().any(|opt| opt.contains(expected)),
            "missing `{expected}` in mention completions: {options:#?}"
        );
    }

    // Filter to custom template and complete with Tab, then pick Swarm work mode and send.
    user.type_in("Database");
    user.press("tab");
    user.type_in("speed up order history query");
    user.click_in("project-room", "How it works: Auto");
    user.click("Swarm");
    user.press("enter");

    let expected_words = Words {
        text: "@Database Tuner speed up order history query".into(),
        wish: Some(WishedMission {
            formation: Formation::Swarm,
            team: None,
        }),
        ..Words::default()
    };
    assert_eq!(
        user.asked(),
        [ProjectCommand::Say {
            project: id(1),
            words: expected_words,
        }
        .into()]
    );
}

#[gpui_kit::test]
async fn background_collaboration_stays_folded_by_default_and_unfolds_spectator_timeline(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::swarm_with_board(Language::EN, 0);
    // Ensure the lead home session has a clear user task and lead reply in shop-web.
    let lead_home = workbench.missions[0].space;
    let home_id = workbench.home(lead_home).map(|s| s.id).unwrap_or_else(|| {
        let mut home = sample::session(1001, Role::Home(lead_home), "", SessionState::Working, 15);
        home.project = lead_home.project;
        let sid = home.id;
        workbench.sessions.push(home);
        sid
    });
    let lead_talk = Script::since(14)
        .after(0, user_entry("Add coupon codes to the checkout"))
        .after(
            2,
            says("Splitting checkout UI, pricing math, and verification across specialists."),
        )
        .over();
    let talks = sample::talks(Language::EN)
        .into_iter()
        .chain(sample::at_it(Language::EN))
        .chain([(home_id, lead_talk)]);
    let backstage = Backstage::with(talks);

    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 960.);
    user.click_in("column", "shop-web");

    // Main feed shows user task, lead summary, and folded background collaboration bar.
    assert!(user.sees("You: Add coupon codes to the checkout"));
    assert!(
        user.everything()
            .contains("Splitting checkout UI, pricing math, and verification across specialists.")
    );
    assert!(user.sees("Spectate"));
    assert!(!user.sees("Fold"));

    // Unfolding reveals internal auto-generated specialists and board updates.
    user.click_in("project-room", "Spectate");
    assert!(user.sees("Fold"));
    let unfolded = user.everything();
    assert!(unfolded.contains("Field"), "{unfolded}");
    assert!(unfolded.contains("Prices"), "{unfolded}");

    // "Open mission beside" opens the full Mission view in a split pane beside the Project Room.
    user.click_in("project-room", "Open mission beside");
    assert_eq!(
        open_panes(&mut user),
        ["shop-web", "Coupons at the checkout"]
    );
}

#[gpui_kit::test]
async fn completed_bot_merges_show_as_notices_while_conflict_landings_and_approvals_render_inline(
    cx: &mut TestAppContext,
) {
    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        ..Workbench::default()
    };

    // 1. A worker whose verified work was already merged locally by the Lead bot.
    let (review, lines) = sample::changes::review(Language::EN);
    let mut merged_worker = sample::session(
        801,
        Role::Direct,
        "Checkout Builder",
        SessionState::Idle(Some(Outcome::Completed)),
        5,
    );
    sample::changes::leave(&mut merged_worker, review.changes.extent());
    if let Some(landing) = &mut merged_worker.landing {
        landing.state = LandingState::Decided(Fate::Merged);
        landing.target_branch = Some("main".into());
        landing.merged_commit = Some(CommitId("a1b2c3d4e5f6".into()));
    }

    // 2. An auto-spawned specialist asking for tool approval in this project.
    let mut asking_worker = sample::session(
        802,
        Role::Direct,
        "Release Runner",
        SessionState::Asking(Dialog::Approval),
        1,
    );
    asking_worker.portrait = Some(Portrait::Drawn(Character::Person(Person::Star)));
    asking_worker.position = Some("Release Manager".into());

    // 3. Another worker that hit a merge hurdle requiring human attention.
    let mut conflict_worker = sample::session(
        803,
        Role::Direct,
        "Migration Worker",
        SessionState::Idle(Some(Outcome::Completed)),
        2,
    );
    sample::changes::leave(&mut conflict_worker, review.changes.extent());
    if let Some(landing) = &mut conflict_worker.landing {
        landing.hurdle = Some(Hurdle::InTheWay {
            folder: "/work/shop-web".into(),
            files: vec!["README.md".into()],
        });
    }

    workbench.sessions = vec![merged_worker, asking_worker, conflict_worker];

    let backstage = Backstage::with([(id(802), sample::publish(Language::EN))]);
    let compared = lines.clone();
    backstage.compares(move |file| Ok(compared[&file.path].clone()));
    backstage.has_changed(id(801), Ok(review.clone()));
    backstage.has_changed(
        id(803),
        Ok(Review {
            changes: review.changes,
            standing: Standing::Conflicts(vec!["README.md".into()]),
        }),
    );

    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 1100.);
    user.click_in("column", "shop-web");

    // Merged work renders as a clean notice with commit SHA, while the conflict landing and live
    // tool approval render inline above the input bar.
    let everything = user.everything();
    assert!(
        everything.contains("Merged into main (a1b2c3d)"),
        "{everything}"
    );
    assert!(
        everything.contains("Release Runner (Release Manager)"),
        "{everything}"
    );
    assert!(user.sees("Allow this once"));
    assert!(
        everything.contains("Migration Worker"),
        "expected unmerged conflict landing card for Migration Worker: {everything}"
    );

    // Alt+1 approves the first inline tool inquiry directly from the Project Room.
    user.press("alt-1");
    assert!(
        user.asked().iter().any(|cmd| matches!(
            cmd,
            Command::Session(SessionCommand::Answer { session, .. }) if *session == id(802)
        )),
        "expected Respond command for asking worker, got {:?}",
        user.asked()
    );
}
