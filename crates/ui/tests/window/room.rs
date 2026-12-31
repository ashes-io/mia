//! The unified room of a trusted project: task submission with work mode and @-mentions, active
//! auto-generated roles, folded background collaboration, completed local merges, and inline
//! decisions.

use std::sync::Arc;

use gpui_kit::{Modifiers, Role as AriaRole, TestAppContext, test::TestWindowExt as _};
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

fn open_room(user: &mut User, project: &str) {
    let place = user.place_in("column", project);
    user.click_at_holding(Modifiers::control(), place);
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

    // Ctrl+clicking (or choosing Open project room) opens its unified Project Room.
    open_room(&mut user, "shop-web");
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
    let mut custom_settings = TemplateSettings::default();
    custom_settings.upsert_custom(BotTemplate {
        id: "custom-db-tuner".into(),
        position: "Database Tuner".into(),
        duty: Duty::Build,
        job: "Optimizes slow SQL queries and indexes.".into(),
        identity: "You tune database queries carefully.".into(),
        agent: None,
        builtin: false,
    });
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
    open_room(&mut user, "shop-web");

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
    open_room(&mut user, "shop-web");

    // Main feed shows user task, lead summary, and folded background collaboration bar.
    assert!(user.sees("You: Add coupon codes to the checkout"));
    assert!(
        user.everything()
            .contains("Splitting checkout UI, pricing math, and verification across specialists.")
    );
    assert!(user.sees("Watch"));
    assert!(!user.sees("Fold"));

    // Unfolding reveals internal auto-generated specialists and board updates.
    user.click_in("project-room", "Watch");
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
    open_room(&mut user, "shop-web");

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

#[gpui_kit::test]
async fn spectator_omits_landed_mission_holders_speaks_step_summaries_and_surfaces_session_failures(
    cx: &mut TestAppContext,
) {
    let mut workbench = sample::swarm_with_board(Language::EN, 0);
    let space = workbench.missions[0].space;
    let goal = workbench.missions[0].terms.goal;
    let expected_roles = workbench
        .sessions
        .iter()
        .filter(|s| {
            (s.project == Some(id(1)) || s.space().and_then(|sp| sp.project) == Some(id(1)))
                && (s.portrait.is_some()
                    || s.position.is_some()
                    || s.template.is_some()
                    || workbench.mission_of(s.id).is_some()
                    || matches!(s.role, Role::Worker { .. }))
        })
        .count();

    // Synthetic mission-landing holder session created when a mission finishes and auto-merges.
    let holder_id: SessionId = id(890);
    let (review, _) = sample::changes::review(Language::EN);
    let mut holder = sample::session(
        890,
        Role::Worker {
            space,
            item: Some(goal),
            parent: None,
        },
        "Coupons at the checkout",
        SessionState::Idle(Some(Outcome::Completed)),
        1,
    );
    sample::changes::leave(&mut holder, review.changes.extent());
    if let Some(landing) = &mut holder.landing {
        landing.state = LandingState::Decided(Fate::Merged);
        landing.target_branch = Some("main".into());
        landing.merged_commit = Some(CommitId("c0ffee123456".into()));
    }
    workbench.sessions.push(holder);
    workbench.missions[0].landing = Some(holder_id);

    // Failed and CannotStart specialist sessions in the project that require user recovery.
    let failed = sample::session(
        891,
        Role::Direct,
        "QA Runner",
        SessionState::Idle(Some(Outcome::Failed {
            reason: "Process exited with code 137".into(),
            retry_at: None,
        })),
        1,
    );
    let cannot_start = sample::session(
        892,
        Role::Direct,
        "Audit Runner",
        SessionState::CannotStart(Obstacle::NotInstalled("codex".into())),
        1,
    );
    workbench.sessions.push(failed);
    workbench.sessions.push(cannot_start);

    let tool_step = Script::since(3)
        .after(1, says("cargo test --workspace: all 49 suites green"))
        .over();
    let backstage = Backstage::with([(id(sample::FIELD), tool_step)]);

    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 1000.);
    open_room(&mut user, "shop-web");

    // Merged notice from the synthetic landing holder still renders in the feed.
    assert!(user.everything().contains("Merged into main (c0ffee1)"));

    // Failed and CannotStart sessions surface inline inside #room-decisions.
    assert!(user.sees("The last turn failed"));
    assert!(user.sees("Process exited with code 137"));
    assert!(user.sees("The agent cannot start"));
    assert!(user.sees("codex is not installed"));

    // Unfolding it exposes spoken step summaries and omits the synthetic landing holder chip.
    user.click_in("project-room", "Watch");
    assert!(user.sees("cargo test --workspace: all 49 suites green"));
    let role_buttons: Vec<String> = user.see(|window| {
        window
            .within("spectator-details")
            .find_all_by_role(AriaRole::Button)
            .into_iter()
            .filter_map(|it| it.label().map(str::to_owned))
            .collect()
    });
    assert_eq!(role_buttons.len(), expected_roles, "{role_buttons:#?}");
    assert!(
        !role_buttons
            .iter()
            .any(|label| label.starts_with("Coupons at the checkout,")),
        "synthetic mission-landing holder leaked into spectator roles: {role_buttons:#?}"
    );
}

#[gpui_kit::test]
async fn room_feed_follows_new_messages_at_the_bottom_and_holds_still_when_scrolled_up(
    cx: &mut TestAppContext,
) {
    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        ..Workbench::default()
    };
    let home = sample::session(910, Role::Direct, "Tech Lead", SessionState::Working, 20);
    let home_id = home.id;
    workbench.sessions.push(home);

    let mut events: Vec<Event> = (1..=24)
        .map(|n| {
            Event::new(
                sample::ago(25 - n),
                Entry::Passage(Passage::Text(format!(
                    "Milestone update {n}: verified chunk generation and block placement."
                ))),
            )
        })
        .collect();
    let talk = sample::Talk {
        events: events.clone(),
        ..sample::Talk::default()
    };
    let backstage = Backstage::with([(home_id, talk)]);

    let mut user = User::with(Ok(Arc::new(workbench)), backstage, cx).await;
    user.resize(960., 540.);
    open_room(&mut user, "shop-web");

    // Opening a long room starts at the bottom.
    assert!(
        user.sees("Milestone update 24: verified chunk generation and block placement."),
        "room should open scrolled to the latest reply"
    );
    assert!(!user.sees("Milestone update 1: verified chunk generation and block placement."));

    // While at the bottom, a newly arriving reply stays in sight automatically.
    events.push(Event::new(
        sample::ago(0),
        Entry::Passage(Passage::Text(
            "Milestone update 25: hotbar and raycast tests all green.".into(),
        )),
    ));
    let bs = user.backstage.clone();
    let latest = events.clone();
    user.act(|_, cx| bs.tell(home_id, latest, Live::default(), cx));
    assert!(user.sees("Milestone update 25: hotbar and raycast tests all green."));

    // Once the user scrolls back to read earlier messages, new replies do not jump the scroll.
    let feed_center = user.place_in(
        "room-feed",
        "Milestone update 25: hotbar and raycast tests all green.",
    );
    user.turn_wheel(feed_center, 900.);
    assert!(!user.sees("Milestone update 25: hotbar and raycast tests all green."));

    events.push(Event::new(
        sample::ago(0),
        Entry::Passage(Passage::Text(
            "Milestone update 26: background save completed.".into(),
        )),
    ));
    let bs = user.backstage.clone();
    user.act(|_, cx| bs.tell(home_id, events, Live::default(), cx));
    assert!(
        !user.sees("Milestone update 26: background save completed."),
        "scrolled-up reader should not be jumped to the bottom"
    );
}

#[gpui_kit::test]
async fn archiving_a_project_session_hides_it_under_archived_closes_its_pane_and_unarchiving_restores_it(
    cx: &mut TestAppContext,
) {
    use gpui_kit::MouseButton;

    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        bots: sample::workbench(Language::EN).bots,
        ..Workbench::default()
    };
    let parser = sample::session(
        920,
        Role::Direct,
        "Try out the new parser",
        SessionState::Idle(Some(Outcome::Completed)),
        180,
    );
    let parser_id = parser.id;
    let lead_space = Space::in_project(id(sample::CELIA), id(1));
    let mut lead_home = sample::session(
        921,
        Role::Home(lead_space),
        "",
        SessionState::Idle(Some(Outcome::Completed)),
        25,
    );
    lead_home.project = Some(id(1));
    let lead_home_id = lead_home.id;
    workbench.sessions = vec![parser, lead_home];

    let mut user = User::of(workbench.clone(), cx).await;
    user.resize(1400., 960.);

    // Idle Direct and project Home sessions stay visible beneath their project even when the
    // project's Room is not open, and no Archived disclosure appears while none are archived.
    let rows = column_buttons(&mut user);
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Try out the new parser, Finished its turn")),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Celia (Engineer), Finished its turn")),
        "{rows:#?}"
    );
    assert!(
        !rows.iter().any(|row| row.starts_with("Archived (")),
        "{rows:#?}"
    );

    // Open the session in a pane: when Archive is refused, the pane stays open.
    user.click_in("column", "Try out the new parser, Finished its turn, 3 h");
    assert_eq!(open_panes(&mut user), ["Try out the new parser"]);
    user.backstage.refuses.replace(Some(Refused::AtWork));
    user.click_in("header", "Session actions");
    user.choose("Archive session");
    assert_eq!(open_panes(&mut user), ["Try out the new parser"]);
    user.click_in("refusal", "Close");
    user.backstage.refuses.replace(None);

    // When Archive succeeds, it closes its open pane immediately, returning the single empty pane to Start.
    user.click_in("header", "Session actions");
    user.choose("Archive session");
    let archive: Command = SessionCommand::Archive {
        session: parser_id,
        archived: true,
    }
    .into();
    assert_eq!(user.asked(), [archive.clone(), archive]);
    assert!(user.sees("What is to be done"));

    workbench.sessions[0].archived = true;
    user.show(Ok(workbench.clone()));

    // Collapsed Archived (1) row replaces it in the sidebar, and palette search omits it.
    let rows = column_buttons(&mut user);
    assert!(
        !rows
            .iter()
            .any(|row| row.starts_with("Try out the new parser, Finished its turn")),
        "{rows:#?}"
    );
    assert!(rows.contains(&"Archived (1)".to_owned()), "{rows:#?}");
    user.press("ctrl-k");
    user.type_in("Try out the new parser");
    let options = user.names(AriaRole::ListBoxOption);
    assert!(
        !options.iter().any(|opt| opt.contains("Items and sessions")),
        "{options:#?}"
    );
    user.press("escape escape");
    assert!(!user.sees("↑↓ choose  ·  Enter open  ·  Escape close"));

    // Expanding Archived (1) reveals the archived session; clicking it shows the archived banner.
    user.click_in("column", "Archived (1)");
    assert!(
        column_buttons(&mut user)
            .iter()
            .any(|row| row.starts_with("Try out the new parser, Finished its turn"))
    );
    user.click_in("column", "Try out the new parser, Finished its turn, 3 h");
    assert_eq!(open_panes(&mut user), ["Try out the new parser"]);
    assert!(user.sees("This session is archived."));
    assert!(user.sees("Unarchive session"));

    // Right-clicking an active project session in the sidebar also archives it.
    let lead_row = user.place_in("column", "Celia (Engineer), Finished its turn, 25 min");
    user.click_at(MouseButton::Right, lead_row);
    user.choose("Archive session");
    assert_eq!(
        user.asked().last(),
        Some(
            &SessionCommand::Archive {
                session: lead_home_id,
                archived: true,
            }
            .into()
        )
    );

    // Unarchiving from the banner sends Archive { archived: false } and restores it when applied.
    user.click("Unarchive session");
    assert_eq!(
        user.asked().last(),
        Some(
            &SessionCommand::Archive {
                session: parser_id,
                archived: false,
            }
            .into()
        )
    );
    workbench.sessions[0].archived = false;
    user.show(Ok(workbench.clone()));
    assert!(!user.sees("This session is archived."));
    let rows = column_buttons(&mut user);
    assert!(
        !rows.iter().any(|row| row.starts_with("Archived (")),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Try out the new parser, Finished its turn")),
        "{rows:#?}"
    );

    // A Home session leading an active Orchestrator mission cannot be archived/deleted from the header,
    // while an archived member of a finished mission still appears under Archived (1).
    let goal = sample::item(500, "Ship parser", sample::CELIA);
    let mission_worktree = Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/data/worktrees/shop-web/ship-parser".into(),
        folder: "/data/worktrees/shop-web/ship-parser".into(),
        branch: "mia/ship-parser".into(),
        start: CommitId("0123abc".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let active_mission = Mission::new(
        id(600),
        lead_space,
        lead_home_id,
        Terms {
            goal: goal.id,
            formation: Formation::Orchestrator,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        },
        mission_worktree,
        sample::ago(5),
    );
    let mut finished_member = sample::session(
        922,
        Role::Worker {
            space: lead_space,
            item: Some(goal.id),
            parent: None,
        },
        "Bolt",
        SessionState::Idle(Some(Outcome::Completed)),
        15,
    );
    finished_member.project = Some(id(1));
    finished_member.archived = true;
    let finished_member_id = finished_member.id;
    let mut finished_mission = active_mission.clone();
    finished_mission.id = id(601);
    finished_mission.members.push(Member {
        session: finished_member_id,
        portrait: Portrait::for_new_bot(None, &[]),
        duty: Duty::Audit,
        takes_over: None,
        appointment: Default::default(),
    });
    finished_mission.end(Ending::Reached, sample::ago(2));
    workbench.items.push(goal);
    workbench.sessions.push(finished_member);
    workbench.missions = vec![active_mission, finished_mission];
    user.show(Ok(workbench));

    user.click_in("column", "Celia (Engineer), Finished its turn, 25 min");
    user.click_in("header", "Session actions");
    assert!(user.sees("New session with Celia"));
    assert!(!user.sees("Archive session"));
    assert!(!user.sees("Delete session"));
    user.press("escape");
    assert!(column_buttons(&mut user).contains(&"Archived (1)".to_owned()));
}

#[gpui_kit::test]
async fn deleting_a_project_session_asks_once_naming_the_session_and_what_will_be_lost(
    cx: &mut TestAppContext,
) {
    use gpui_kit::MouseButton;

    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        ..Workbench::default()
    };
    let parser = sample::session(
        930,
        Role::Direct,
        "Try out the new parser",
        SessionState::Idle(Some(Outcome::Completed)),
        180,
    );
    let parser_id = parser.id;

    let mut worktree_session = sample::session(
        931,
        Role::Direct,
        "Draft checkout refactor",
        SessionState::Idle(Some(Outcome::Completed)),
        10,
    );
    worktree_session.archived = true;
    worktree_session.worktree = Some(Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/data/worktrees/shop-web/checkout-refactor".into(),
        folder: "/data/worktrees/shop-web/checkout-refactor".into(),
        branch: "mia/checkout-refactor".into(),
        start: CommitId("0199abc".into()),
        target: Some("main".into()),
        left_out: 0,
    });
    let worktree_id = worktree_session.id;
    workbench.sessions = vec![parser, worktree_session];

    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 960.);

    // Right-clicking a session in the sidebar and choosing Delete session opens ask_once naming
    // the session and its transcript loss; Keep it cancels cleanly.
    let parser_row = user.place_in("column", "Try out the new parser, Finished its turn, 3 h");
    user.click_at(MouseButton::Right, parser_row);
    user.choose("Delete session");
    assert_eq!(
        user.hears_about("Delete Try out the new parser?")
            .as_deref(),
        Some("Its transcript will be deleted for good.")
    );
    user.click("Keep it");
    assert_eq!(user.asked(), []);

    // Deleting from the pane header Session actions menu dispatches SessionCommand::Delete on confirm.
    user.click_in("column", "Try out the new parser, Finished its turn, 3 h");
    user.click_in("header", "Session actions");
    user.choose("Delete session");
    assert!(user.sees("Delete Try out the new parser?"));
    user.click("Delete for good");
    assert_eq!(user.asked(), [SessionCommand::Delete(parser_id).into()]);

    // Deleting an archived session with a worktree from the archived banner warns about both its
    // transcript and unmerged worktree changes.
    user.click_in("column", "Archived (1)");
    user.click_in(
        "column",
        "Draft checkout refactor, Finished its turn, 10 min",
    );
    assert!(user.sees("This session is archived."));
    user.click("Delete session");
    assert_eq!(
        user.hears_about("Delete Draft checkout refactor?")
            .as_deref(),
        Some("Its transcript and any unmerged worktree changes will be deleted for good.")
    );
    user.click("Delete for good");
    assert_eq!(
        user.asked().last(),
        Some(&SessionCommand::Delete(worktree_id).into())
    );
}

#[gpui_kit::test]
async fn room_multi_thread_strip_filters_feed_routes_say_and_stop_and_shows_multi_mission_pills(
    cx: &mut TestAppContext,
) {
    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        bots: sample::workbench(Language::EN).bots,
        ..Workbench::default()
    };
    let space = Space::in_project(id(sample::CELIA), id(1));

    let mut line_a = sample::session(
        941,
        Role::Home(space),
        "Fix checkout totals",
        SessionState::Working,
        10,
    );
    line_a.project = Some(id(1));
    let mut line_b = sample::session(
        942,
        Role::Home(space),
        "Audit webhook retries",
        SessionState::Working,
        6,
    );
    line_b.project = Some(id(1));

    // Also attach two active missions to verify multi-mission spectator pills.
    let goal_a = sample::item(951, "Checkout totals", sample::CELIA);
    let goal_b = sample::item(952, "Webhook retries", sample::CELIA);
    let make_worktree = |branch: &str| Worktree {
        repository: "/work/shop-web/.git".into(),
        path: format!("/data/worktrees/shop-web/{branch}").into(),
        folder: format!("/data/worktrees/shop-web/{branch}").into(),
        branch: format!("mia/{branch}"),
        start: CommitId("0123abc".into()),
        target: Some("main".into()),
        left_out: 0,
    };
    let mission_a = Mission::new(
        id(961),
        space,
        line_a.id,
        Terms {
            goal: goal_a.id,
            formation: Formation::Swarm,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        },
        make_worktree("checkout"),
        sample::ago(10),
    );
    let mission_b = Mission::new(
        id(962),
        space,
        line_b.id,
        Terms {
            goal: goal_b.id,
            formation: Formation::Orchestrator,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        },
        make_worktree("webhooks"),
        sample::ago(6),
    );

    // Single-session baseline: thread strip is omitted when < 2 threads exist.
    workbench.sessions = vec![line_a.clone()];
    let talk_a = Script::since(9)
        .after(0, user_entry("Fix rounding in checkout"))
        .after(1, says("Checking tax rounding rules."))
        .over();
    let talk_b = Script::since(5)
        .after(0, user_entry("Audit retry backoff"))
        .after(1, says("Inspecting webhook retry queue."))
        .over();
    let backstage = Backstage::with([(line_a.id, talk_a), (line_b.id, talk_b)]);

    let mut user = User::with(Ok(Arc::new(workbench.clone())), backstage, cx).await;
    user.resize(1400., 960.);
    open_room(&mut user, "shop-web");
    assert!(!user.sees("All"));

    // Add second concurrent thread: Active threads strip appears with All + both threads.
    workbench.sessions = vec![line_a.clone(), line_b.clone()];
    user.show(Ok(workbench.clone()));
    assert!(user.sees("All"));
    assert!(user.everything().contains("Checking tax rounding rules."));
    assert!(
        user.everything()
            .contains("Inspecting webhook retry queue.")
    );

    // Clicking a thread pill filters the feed, routes composer Say to SessionCommand::Say, and
    // stops only that thread.
    user.click_in("room-threads", "Audit webhook retries");
    assert!(
        user.everything()
            .contains("Inspecting webhook retry queue.")
    );
    assert!(!user.everything().contains("Checking tax rounding rules."));

    user.click("Message");
    user.type_in("Check jitter bounds");
    user.press("enter");
    assert_eq!(
        user.asked().last(),
        Some(
            &SessionCommand::Say {
                session: line_b.id,
                words: "Check jitter bounds".into(),
                steer: false,
            }
            .into()
        )
    );

    user.backstage.sent.borrow_mut().clear();
    user.click_in("project-room", "Stop");
    assert_eq!(user.asked(), [SessionCommand::Interrupt(line_b.id).into()]);

    // Ctrl+click on a thread pill opens it beside the Room.
    let pill_a = user.place_in("room-threads", "Fix checkout totals");
    user.click_at_holding(Modifiers::control(), pill_a);
    assert_eq!(open_panes(&mut user), ["shop-web", "Fix checkout totals"]);

    // Returning to All and adding two active missions shows per-mission pills instead of a single
    // "Open mission beside" button.
    user.press("alt-left");
    user.click_in("room-threads", "All");
    workbench.items = vec![goal_a, goal_b];
    workbench.missions = vec![mission_a, mission_b];
    user.show(Ok(workbench));
    assert!(!user.sees("Open mission beside"));
    let spectator = user.everything();
    assert!(spectator.contains("Checkout totals"), "{spectator}");
    assert!(spectator.contains("Webhook retries"), "{spectator}");
}

#[gpui_kit::test]
async fn project_room_and_direct_project_session_offer_files_panel_with_project_memory(
    cx: &mut TestAppContext,
) {
    let mut workbench = Workbench {
        projects: sample::workbench(Language::EN).projects,
        ..Workbench::default()
    };
    let mut direct = sample::session(
        971,
        Role::Direct,
        "Debug checkout",
        SessionState::Idle(None),
        3,
    );
    direct.project = Some(id(1));
    workbench.sessions = vec![direct];

    let mut user = User::of(workbench, cx).await;
    user.backstage.project_files.borrow_mut().insert(
        id(1),
        [
            (
                BotFile::ProjectMemory,
                "- Always run migrations offline.\n".into(),
            ),
            (
                BotFile::ProjectTopic("deploy".into()),
                "Tag releases vX.Y.Z.\n".into(),
            ),
        ]
        .into(),
    );
    user.resize(1400., 960.);

    // Project Room offers Panel::Files with Project memory and Project topics (no bot Identity).
    open_room(&mut user, "shop-web");
    user.click("Side panel");
    user.click("Files");
    assert!(user.sees("Project memory  ·  shop-web"));
    assert!(user.everything().contains("Always run migrations offline."));
    assert!(user.sees("Project topics"));
    assert!(!user.sees("Identity"));

    // Editing Project memory from Room sends ProjectCommand::WriteMemory.
    user.click("Change Project memory");
    user.press("ctrl-a");
    user.type_in("- Always run migrations offline.\n- Never drop columns directly.");
    user.click("Save Project memory");
    assert!(user.asked().iter().any(|cmd| matches!(
        cmd,
        Command::Project(ProjectCommand::WriteMemory {
            project,
            tier: MemoryTier::LongTerm,
            topic: None,
            ..
        }) if *project == id(1)
    )));

    // A project-backed Direct session also offers Panel::Files with Instructions + Project memory.
    user.click_in("column", "Debug checkout, Ready, 3 min");
    user.click("Files");
    assert!(user.sees("Instructions"));
    assert!(user.sees("Project memory  ·  shop-web"));
    assert!(user.everything().contains("Never drop columns directly."));
    assert!(!user.sees("Identity"));
}
