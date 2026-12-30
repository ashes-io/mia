//! Session-scoped work isolation: concurrent tasks on one bot share only identity and memory
//! while isolating missions, proposals, items, workers, mail, overview, and merge locking;
//! isolated task session creation via `ProjectCommand::StartSession`, `BotCommand::StartSession`,
//! and `ProjectCommand::Say`; and `Role::Run` report/reply routing.

use std::thread;

use jiff::{SignedDuration, Timestamp};
use mia_domain::*;
use serde_json::json;

use crate::{
    agent::*,
    bench::*,
    landing::{git, write},
    proposals::as_proposed,
};

fn set_window_language(bench: &Bench, tag: &str) {
    bench.does(Command::Set {
        name: "window".into(),
        value: json!({ "language": tag }),
    });
}

/// Ends the current turn and returns the next incoming message or prompt.
#[track_caller]
fn next_turn(actor: &Actor) -> String {
    actor.ends(Outcome::Completed);
    actor.begins()
}

/// Opens a new concurrent Home session on `space` and sends an initial message so its agent is
/// live and in a turn.
fn open_busy_line(bench: &Bench, space: Space, text: &str) -> (SessionId, Actor) {
    let id = new_id();
    bench.does(BotCommand::StartSession { id, space });
    bench.does(SessionCommand::Say {
        session: id,
        words: text.into(),
        steer: false,
    });
    let actor = bench.stage.enter();
    assert_eq!(actor.begins(), text);
    (id, actor)
}

#[test]
fn same_bot_runs_concurrent_swarm_and_teamwork_missions_in_isolation_while_sharing_memory() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let ada = bench.bot("Ada");
    let space = bench.joins(ada, project);

    // Line A: primary Home. Line B: concurrent sibling Home on the exact same bot and space.
    let home_a = bench.busy_in(space);
    let home_a_id = bench.now().home(space).unwrap().id;
    let (home_b_id, home_b) = open_busy_line(&bench, space, "Second concurrent line");
    assert_ne!(home_a_id, home_b_id);

    // Shared memory written from line A is immediately readable from line B.
    home_a
        .calls(
            "remember",
            json!({"scope": "bot", "mode": "replace", "text": "Always keep codec zero-copy."}),
        )
        .unwrap();
    let remembered = home_b
        .calls("read_memory", json!({"scope": "bot"}))
        .unwrap();
    assert!(
        remembered.contains("Always keep codec zero-copy."),
        "{remembered}"
    );

    // Line A creates item #1 and starts a Swarm mission (bot-led).
    home_a
        .calls(
            "create_item",
            json!({"title": "Swarm line", "done_means": "Swarm works."}),
        )
        .unwrap();
    home_a
        .calls("begin_mission", json!({"item": 1, "formation": "swarm"}))
        .unwrap();
    let home_a = bench.renewed(home_a);
    assert!(home_a.begins().contains("Nobody is at work"));
    home_a
        .calls(
            "add_part",
            json!({"title": "Swarm parser", "done_means": "Parses.", "owns": ["swarm.txt"]}),
        )
        .unwrap();
    home_a
        .calls(
            "add_member",
            json!({"name": "Alpha", "duty": "build", "task": "Write swarm.txt", "item": 2}),
        )
        .unwrap();
    let (alpha, _) = bench.next_member();

    // Line B creates its own item #3 and starts a Teamwork mission (member-led) concurrently on
    // the exact same bot and space.
    home_b
        .calls(
            "create_item",
            json!({"title": "Teamwork line", "done_means": "Teamwork works."}),
        )
        .unwrap();
    home_b
        .calls(
            "begin_mission",
            json!({
                "item": 3,
                "formation": "teamwork",
                "requirements": [{"text": "Fast", "check": "bench passes"}],
                "off_limits": ["public API"],
            }),
        )
        .unwrap();
    let proposal_b = bench
        .now()
        .proposal_of_session(home_b_id)
        .expect("line B has its own proposal")
        .clone();
    assert!(bench.now().proposal_of_session(home_a_id).is_none());

    // Speaking to line A must NOT clear line B's open proposal.
    home_a.ends(Outcome::Completed);
    bench.does(SessionCommand::Say {
        session: home_a_id,
        words: "Keep going on line A".into(),
        steer: false,
    });
    assert!(home_a.begins().contains("Keep going on line A"));
    assert!(bench.now().proposal_of_session(home_b_id).is_some());

    // Approve line B's Teamwork proposal.
    bench.does(as_proposed(&proposal_b));
    let (lead_b, _) = bench.next_lead();
    let home_b = bench.renewed(home_b);
    bench.does(SessionCommand::Say {
        session: home_b_id,
        words: "Status on line B".into(),
        steer: false,
    });
    assert!(home_b.begins().contains("Status on line B"));

    lead_b
        .calls(
            "add_milestone",
            json!({"title": "Phase one", "done_means": "Phase one passes."}),
        )
        .unwrap();
    lead_b
        .calls(
            "add_part",
            json!({
                "title": "Teamwork codec",
                "done_means": "Encodes.",
                "owns": ["teamwork.txt"],
            }),
        )
        .unwrap();
    lead_b
        .calls(
            "add_member",
            json!({"name": "Beta", "duty": "build", "task": "Write teamwork.txt", "item": 5}),
        )
        .unwrap();
    let (beta, _) = bench.next_member();

    // Both missions are active concurrently on the same Space, owned by their distinct sessions.
    let wb = bench.now();
    assert_eq!(wb.missions_in(space).count(), 2);
    let mission_a = wb.mission_of_session(home_a_id).unwrap();
    let mission_b = wb.mission_of_session(home_b_id).unwrap();
    assert_ne!(mission_a.id, mission_b.id);
    assert_eq!(mission_a.terms.formation, Formation::Swarm);
    assert_eq!(mission_b.terms.formation, Formation::Teamwork);

    // Overview, workers, and items are strictly isolated per session line.
    let overview_a = home_a.calls("overview", json!({})).unwrap();
    assert!(overview_a.contains("Swarm line"), "{overview_a}");
    assert!(overview_a.contains("Alpha"), "{overview_a}");
    assert!(!overview_a.contains("Teamwork line"), "{overview_a}");
    assert!(!overview_a.contains("Beta"), "{overview_a}");

    let overview_b = home_b.calls("overview", json!({})).unwrap();
    assert!(overview_b.contains("Teamwork codec"), "{overview_b}");
    assert!(overview_b.contains("Beta"), "{overview_b}");
    assert!(!overview_b.contains("Swarm line"), "{overview_b}");
    assert!(!overview_b.contains("Alpha"), "{overview_b}");

    // Cross-line worker/item/member access is rejected.
    assert!(
        home_a
            .calls("read_worker", json!({"worker": "Beta"}))
            .is_err()
    );
    assert!(
        home_a
            .calls("stop_worker", json!({"worker": "Beta"}))
            .is_err()
    );
    assert!(
        home_a
            .calls("update_item", json!({"item": 5, "state": "done"}))
            .is_err()
    );
    assert!(
        home_a
            .calls(
                "replace_member",
                json!({"member": "Beta", "who": 1, "task": "Hijack"})
            )
            .is_err()
    );

    // Both Swarm (bot-led) and Teamwork (member-led) host sessions are protected from archive and
    // delete while their missions run.
    assert_eq!(
        bench.tries(SessionCommand::Delete(home_a_id)),
        Err(Refused::InMission)
    );
    assert_eq!(
        bench.tries(SessionCommand::Archive {
            session: home_a_id,
            archived: true,
        }),
        Err(Refused::InMission)
    );
    assert_eq!(
        bench.tries(SessionCommand::Delete(home_b_id)),
        Err(Refused::InMission)
    );
    assert_eq!(
        bench.tries(SessionCommand::Archive {
            session: home_b_id,
            archived: true,
        }),
        Err(Refused::InMission)
    );

    // A third idle sibling Home on the same bot is NOT marked `is_beside_mission` and CAN start
    // another mission independently.
    let (home_c_id, home_c) = open_busy_line(&bench, space, "Third idle line");
    assert!(bench.now().can_start_mission(home_c_id));
    assert!(!bench.now().can_start_mission(home_a_id));
    assert!(!bench.now().can_start_mission(home_b_id));
    assert!(
        !home_c.setup.instructions.contains("A mission goes on here"),
        "{}",
        home_c.setup.instructions
    );
    assert!(
        home_b.setup.instructions.contains("A mission goes on here"),
        "{}",
        home_b.setup.instructions
    );

    // Mission A falls silent once Alpha reports failure and `home_a` goes idle, even though
    // sibling Mission B still has active working members (`lead_b` and `beta`) in the same space.
    alpha.finishes(false);
    let report_a = next_turn(&home_a);
    assert!(report_a.contains("Alpha"), "{report_a}");
    let silence_nudge = next_turn(&home_a);
    assert!(silence_nudge.contains("Swarm parser"), "{silence_nudge}");
    assert!(!silence_nudge.contains("Teamwork codec"), "{silence_nudge}");
    assert!(!silence_nudge.contains("Beta"), "{silence_nudge}");
    home_a.ends(Outcome::Completed);
    bench.sees(|wb| {
        wb.mission_of_session(home_a_id)
            .is_some_and(|m| m.state() == MissionState::Stopped(Halt::Silence))
            && wb
                .mission_of_session(home_b_id)
                .is_some_and(Mission::is_at_work)
    });

    // Clean up open turns so actors leave gracefully.
    for actor in [beta, lead_b, home_b, home_c] {
        actor.ends(Outcome::Completed);
    }
}

#[test]
fn orchestrator_and_workflow_run_concurrently_revise_works_beside_sibling_and_merges_serialize() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let project_path = bench.folder.path().join("decoder");
    let ada = bench.bot("Ada");
    let space = bench.joins(ada, project);

    // Primary Home (line A) + sibling Home (line B).
    let home_a = bench.busy_in(space);
    let home_a_id = bench.now().home(space).unwrap().id;
    let (home_b_id, home_b) = open_busy_line(&bench, space, "Workflow line");

    // Line A starts an Orchestrator mission and writes `alpha.txt`.
    home_a
        .calls(
            "create_item",
            json!({"title": "Alpha mission", "done_means": "Alpha file exists."}),
        )
        .unwrap();
    home_a
        .calls(
            "begin_mission",
            json!({"item": 1, "formation": "orchestrator"}),
        )
        .unwrap();
    let home_a = bench.renewed(home_a);
    let _ = home_a.begins();
    home_a
        .calls(
            "add_part",
            json!({"title": "Alpha file", "done_means": "Created.", "owns": ["alpha.txt"]}),
        )
        .unwrap();
    home_a
        .calls(
            "add_member",
            json!({"name": "AlphaBuilder", "duty": "build", "task": "Write alpha.txt", "item": 2}),
        )
        .unwrap();
    let (alpha_builder, alpha_dir) = bench.next_member();
    write(&alpha_dir, &[("alpha.txt", "v1\n")]);
    alpha_builder.finishes(true);
    assert!(next_turn(&home_a).contains("AlphaBuilder"));
    home_a
        .calls("update_item", json!({"item": 2, "state": "done"}))
        .unwrap();
    bench.sees_done(2);

    // Line B starts a Workflow mission concurrently on the exact same bot.
    home_b
        .calls(
            "create_item",
            json!({"title": "Beta workflow", "done_means": "Beta file exists."}),
        )
        .unwrap();
    home_b
        .calls(
            "begin_mission",
            json!({
                "item": 3,
                "script": "out = agent(\"Write beta.txt.\", duty=\"build\")\nprint(out)\n",
            }),
        )
        .unwrap();
    home_b.ends(Outcome::Completed);
    let proposal_b = bench.now().proposal_of_session(home_b_id).unwrap().clone();
    bench.does(as_proposed(&proposal_b));
    let beta_worker = bench.stage.enter();
    assert!(beta_worker.begins().contains("Write beta.txt."));

    // Workflow host session `home_b` is protected from delete and archive while running.
    assert_eq!(
        bench.tries(SessionCommand::Delete(home_b_id)),
        Err(Refused::InMission)
    );
    assert_eq!(
        bench.tries(SessionCommand::Archive {
            session: home_b_id,
            archived: true,
        }),
        Err(Refused::InMission)
    );

    // Block automatic merge of Mission A via an untracked conflicting file so Mission A lands
    // undecided and we can test `Deed::Revise` while Mission B is STILL actively running!
    write(&project_path, &[("alpha.txt", "local conflict\n")]);
    home_a
        .calls("end_mission", json!({"reached": true}))
        .unwrap();
    let mission_a_id = bench
        .sees(|wb| {
            wb.missions.iter().any(|m| {
                m.session == Some(home_a_id) && m.state() == MissionState::Over(Ending::Reached)
            })
        })
        .missions
        .iter()
        .find(|m| m.session == Some(home_a_id))
        .unwrap()
        .id;
    let home_a = bench.renewed(home_a);
    let landing_a = bench
        .sees(|wb| {
            wb.mission(mission_a_id)
                .and_then(|m| m.landing)
                .and_then(|id| wb.session(id))
                .is_some_and(Session::is_undecided)
        })
        .mission(mission_a_id)
        .unwrap()
        .landing
        .unwrap();

    // `Deed::Revise` on Mission A succeeds EVEN THOUGH sibling line B is running its Workflow!
    bench.does(Command::Changes {
        worker: landing_a,
        deed: Deed::Revise(vec![
            FileNote {
                file: "alpha.txt".into(),
                text: "Please also add v2.".into(),
            },
            FileNote {
                file: "notes.txt".into(),
                text: "Check summary on line A.".into(),
            },
        ]),
    });
    home_a.leaves();
    bench.sees(|wb| {
        wb.items
            .iter()
            .any(|item| item.number == 2 && !item.is_closed())
    });
    let mission_a = bench.now().mission(mission_a_id).unwrap().clone();
    assert!(mission_a.is_at_work());
    assert!(bench.now().mission_of_session(home_b_id).is_some());

    // Finish Beta's Workflow mission: its report goes ONLY to `home_b`, NOT to `home_a`!
    std::fs::remove_file(project_path.join("alpha.txt")).unwrap();
    write(beta_worker.setup.folder.path(), &[("beta.txt", "beta\n")]);
    beta_worker
        .calls(
            "report",
            json!({"succeeded": true, "text": "Beta done.", "result": "beta-ok"}),
        )
        .unwrap();
    beta_worker.ends(Outcome::Completed);
    beta_worker.leaves();
    let workflow_report = home_b.begins();
    assert!(
        workflow_report.contains("kind=\"report\"") && workflow_report.contains("beta-ok"),
        "{workflow_report}"
    );
    home_b.ends(Outcome::Completed);
    let files = git(&project_path, &["ls-tree", "--name-only", "main"]);
    assert!(files.contains("beta.txt"), "{files}");

    // End Mission A cleanly: both the reopened builder and renewed `home_a` wake up (with the
    // lead note routed strictly to `home_a`, not `home_b`).
    let first = bench.stage.enter();
    let second = bench.stage.enter();
    let (revised_builder, home_a) = if first.setup.instructions.contains("You are AlphaBuilder") {
        (first, second)
    } else {
        (second, first)
    };
    assert!(revised_builder.begins().contains("Please also add v2."));
    write(
        revised_builder.setup.folder.path(),
        &[("alpha.txt", "v2\n")],
    );
    revised_builder.finishes(true);
    let lead_prompt = home_a.begins();
    assert!(
        lead_prompt.contains("Check summary on line A."),
        "{lead_prompt}"
    );
    assert!(next_turn(&home_a).contains("AlphaBuilder"));
    home_a
        .calls("update_item", json!({"item": 2, "state": "done"}))
        .unwrap();
    bench.sees_done(2);
    home_a
        .calls("end_mission", json!({"reached": true}))
        .unwrap();
    let home_a = bench.renewed(home_a);

    // Concurrent standalone workers on line A and line B merge disjoint files simultaneously on
    // the same repository without racing.
    bench.does(SessionCommand::Say {
        session: home_a_id,
        words: "Start worker one".into(),
        steer: false,
    });
    let _ = home_a.begins();
    home_a
        .calls(
            "start_worker",
            json!({"project": "decoder", "task": "Create one.txt"}),
        )
        .unwrap();
    let w1 = bench.stage.enter();
    let _ = w1.begins();
    write(w1.setup.folder.path(), &[("one.txt", "1\n")]);
    w1.finishes(true);
    let w1_name = bench
        .now()
        .workers_of_session(home_a_id)
        .find(|w| w.title.starts_with("Create one.txt"))
        .unwrap()
        .title
        .clone();
    let _ = next_turn(&home_a);

    bench.does(SessionCommand::Say {
        session: home_b_id,
        words: "Start worker two".into(),
        steer: false,
    });
    let _ = home_b.begins();
    home_b
        .calls(
            "start_worker",
            json!({"project": "decoder", "task": "Create two.txt"}),
        )
        .unwrap();
    let w2 = bench.stage.enter();
    let _ = w2.begins();
    write(w2.setup.folder.path(), &[("two.txt", "2\n")]);
    w2.finishes(true);
    let w2_name = bench
        .now()
        .workers_of_session(home_b_id)
        .find(|w| w.title.starts_with("Create two.txt"))
        .unwrap()
        .title
        .clone();
    let _ = next_turn(&home_b);

    // Merge both workers concurrently from two threads and verify both land cleanly on `main`.
    let merge_a = json!({"worker": w1_name, "message": "Add one.txt"});
    let merge_b = json!({"worker": w2_name, "message": "Add two.txt"});
    let ((home_a, res_a), (home_b, res_b)) = thread::scope(|s| {
        let ha = s.spawn(move || {
            let res = home_a.calls("merge_worker", merge_a);
            (home_a, res)
        });
        let hb = s.spawn(move || {
            let res = home_b.calls("merge_worker", merge_b);
            (home_b, res)
        });
        (ha.join().unwrap(), hb.join().unwrap())
    });
    assert!(res_a.is_ok(), "merge A failed: {res_a:?}");
    assert!(res_b.is_ok(), "merge B failed: {res_b:?}");
    let final_files = git(&project_path, &["ls-tree", "--name-only", "main"]);
    assert!(
        final_files.contains("one.txt") && final_files.contains("two.txt"),
        "{final_files}"
    );
    home_a.ends(Outcome::Completed);
    home_b.ends(Outcome::Completed);
}

#[test]
fn start_project_session_spawns_dedicated_bot_with_project_memory_or_opens_parallel_line_on_mentioned_bot()
 {
    let bench = Bench::new();
    set_window_language(&bench, "en");
    let untrusted = bench.project("untrusted", false);
    let project = bench.repository("decoder");

    // Project shared memory is inherited by every newly spawned dedicated bot.
    bench.does(ProjectCommand::WriteMemory {
        project,
        tier: MemoryTier::LongTerm,
        topic: None,
        text: "All codecs must stay streaming-safe.".into(),
        seen: None,
    });

    // Untrusted project refuses `ProjectCommand::StartSession`.
    assert_eq!(
        bench.tries(ProjectCommand::StartSession {
            id: new_id(),
            project: untrusted,
            words: "Do work".into(),
        }),
        Err(Obstacle::NotTrusted.into())
    );

    // 1. Plain `ProjectCommand::StartSession` with a `WishedMission` spawns a dedicated bot +
    //    Home session with the requested id, preserving `wish` and inheriting project memory.
    let first_id = new_id();
    let wish = WishedMission {
        formation: Formation::Swarm,
        team: None,
    };
    bench.does(ProjectCommand::StartSession {
        id: first_id,
        project,
        words: Words {
            wish: Some(wish),
            ..Words::from("Implement LZ4 framing")
        },
    });
    let first = bench.stage.enter();
    assert!(
        first
            .setup
            .instructions
            .contains("All codecs must stay streaming-safe."),
        "{}",
        first.setup.instructions
    );
    let first_input = first.begins();
    assert!(
        first_input.contains("Implement LZ4 framing"),
        "{first_input}"
    );
    assert!(
        first_input.contains("in the formation `swarm`"),
        "{first_input}"
    );
    let wb = bench.now();
    assert_eq!(wb.bots.len(), 1);
    let first_session = wb.session(first_id).unwrap();
    let first_bot = wb.bot(first_session.bot().unwrap()).unwrap().clone();
    assert_eq!(first_session.title, "Implement LZ4 framing");
    assert_eq!(first_session.wish, Some(wish));

    // 2. A second plain `ProjectCommand::StartSession` spawns a SECOND distinct dedicated bot.
    let second_id = new_id();
    bench.does(ProjectCommand::StartSession {
        id: second_id,
        project,
        words: "Benchmark Zstd decompression".into(),
    });
    let second = bench.stage.enter();
    assert!(second.begins().contains("Benchmark Zstd decompression"));
    let wb = bench.now();
    assert_eq!(wb.bots.len(), 2);
    let second_session = wb.session(second_id).unwrap();
    assert_ne!(second_session.bot(), Some(first_bot.id));

    // 3. `ProjectCommand::StartSession` starting with `@<ExistingBotName>` does NOT spawn a new
    //    bot — it opens a NEW concurrent `Role::Home` on that existing bot's Space!
    let parallel_id = new_id();
    let prompt = format!("@{} Audit checksum edge cases", first_bot.name);
    bench.does(ProjectCommand::StartSession {
        id: parallel_id,
        project,
        words: prompt.clone().into(),
    });
    let parallel = bench.stage.enter();
    assert_eq!(parallel.begins(), prompt);
    let wb = bench.now();
    assert_eq!(
        wb.bots.len(),
        2,
        "must reuse existing bot, not spawn a third"
    );
    let parallel_session = wb.session(parallel_id).unwrap();
    assert_eq!(parallel_session.space(), first_session.space());
    assert_ne!(parallel_session.id, first_session.id);
    assert_eq!(wb.homes(first_session.space().unwrap()).count(), 2);

    // 4. `BotCommand::StartSession` refuses untrusted projects, and editing the bot's name does
    //    NOT clobber custom task titles on its concurrent Home lines.
    assert_eq!(
        bench.tries(BotCommand::StartSession {
            id: new_id(),
            space: Space::in_project(first_bot.id, untrusted),
        }),
        Err(Obstacle::NotTrusted.into())
    );
    bench.does(BotCommand::Edit(Bot {
        name: "RenamedLead".into(),
        ..first_bot
    }));
    let wb = bench.now();
    assert_eq!(
        wb.session(first_id).unwrap().title,
        "Implement LZ4 framing",
        "custom task title on first line must not be overwritten on bot rename"
    );

    for actor in [first, second, parallel] {
        actor.ends(Outcome::Completed);
    }
}

#[test]
fn project_say_honors_mention_with_wish_and_spawns_isolated_line_when_target_is_in_mission() {
    let bench = Bench::new();
    set_window_language(&bench, "zh-Hans");
    let project = bench.repository("decoder");

    // `@安全审计员` WITH a `WishedMission` must resolve the mention (not bypass to `tech-lead`).
    let wish = WishedMission {
        formation: Formation::Swarm,
        team: None,
    };
    bench.does(ProjectCommand::Say {
        project,
        words: Words {
            wish: Some(wish),
            ..Words::from("@安全审计员 审计鉴权边界")
        },
    });
    let auditor = bench.stage.enter();
    assert!(
        auditor
            .setup
            .instructions
            .contains("trace trust boundaries, credentials, sandboxes"),
        "{}",
        auditor.setup.instructions
    );
    let told = auditor.begins();
    assert!(told.contains("@安全审计员 审计鉴权边界"), "{told}");
    assert!(told.contains("in the formation `swarm`"), "{told}");

    let wb = bench.now();
    assert_eq!(wb.bots.len(), 1);
    let auditor_session = wb.sessions[0].clone();
    let auditor_bot = wb.bot(auditor_session.bot().unwrap()).unwrap().clone();
    let auditor_space = auditor_session.space().unwrap();

    // Start an active mission on the auditor's primary Home (`wish` requires proposal approval).
    auditor
        .calls(
            "create_item",
            json!({"title": "Auth audit", "done_means": "Auth checked."}),
        )
        .unwrap();
    auditor
        .calls("begin_mission", json!({"item": 1, "formation": "swarm"}))
        .unwrap();
    let auditor_proposal = bench
        .now()
        .proposal_of_session(auditor_session.id)
        .expect("wish-driven begin_mission opens a proposal")
        .clone();
    bench.does(as_proposed(&auditor_proposal));
    let auditor = bench.renewed(auditor);
    let _ = auditor.begins();
    assert!(bench.now().mission_of_session(auditor_session.id).is_some());

    // Mentioning the same auditor again while its primary Home is busy in a mission opens a fresh
    // concurrent `Role::Home` line on that same bot instead of colliding!
    bench.does(ProjectCommand::Say {
        project,
        words: format!("@{} 再查一下 CSP 头", auditor_bot.name).into(),
    });
    let auditor_line_2 = bench.stage.enter();
    assert!(auditor_line_2.begins().contains("再查一下 CSP 头"));
    let wb = bench.now();
    assert_eq!(wb.bots.len(), 1, "same bot gains a second concurrent line");
    assert_eq!(wb.homes(auditor_space).count(), 2);

    // Unmentioned `ProjectCommand::Say` spawns a `tech-lead`, starts a mission on it, and a
    // subsequent unmentioned `ProjectCommand::Say` spawns an isolated fresh bot instead of
    // colliding with the busy mission!
    bench.does(ProjectCommand::Say {
        project,
        words: "实现第一个任务".into(),
    });
    let lead_1 = bench.stage.enter();
    let _ = lead_1.begins();
    lead_1
        .calls(
            "create_item",
            json!({"title": "Task one", "done_means": "Done."}),
        )
        .unwrap();
    lead_1
        .calls(
            "begin_mission",
            json!({"item": 2, "formation": "orchestrator"}),
        )
        .unwrap();
    let lead_1 = bench.renewed(lead_1);
    let _ = lead_1.begins();
    let bots_before = bench.now().bots.len();

    bench.does(ProjectCommand::Say {
        project,
        words: "并发的第二个任务".into(),
    });
    let lead_2 = bench.stage.enter();
    assert!(lead_2.begins().contains("并发的第二个任务"));
    assert_eq!(
        bench.now().bots.len(),
        bots_before + 1,
        "busy lead triggers a fresh isolated bot instead of colliding"
    );

    for actor in [auditor, auditor_line_2, lead_1, lead_2] {
        actor.ends(Outcome::Completed);
    }
}

#[test]
fn automation_new_session_run_routes_worker_reports_and_replies_back_to_run_session() {
    let bench = Bench::new();
    bench.at("2026-12-23T09:00:00Z");
    let project = bench.repository("decoder");
    let ada = bench.bot("Ada");
    let grace = bench.bot("Grace");
    let ada_space = bench.joins(ada, project);
    let _grace_space = bench.joins(grace, project);

    // Primary Home of Ada exists and stays quiet throughout.
    let ada_home = bench.busy_in(ada_space);
    ada_home.ends(Outcome::Completed);

    // Schedule an automation that runs in a fresh `Role::Run` session.
    let automation_id = new_id();
    let plan = Plan {
        name: "Nightly audit".into(),
        wake: Wake::At {
            schedule: Schedule::Once("2026-12-23T10:00:00Z".parse::<Timestamp>().unwrap()),
            grace: SignedDuration::ZERO,
        },
        instructions: "Run checks and ask Grace.".into(),
        run_in: RunIn::NewSession,
        precheck: None,
    };
    bench.does(AutomationCommand::Create {
        id: automation_id,
        space: ada_space,
        plan,
    });

    bench.at("2026-12-23T10:00:00Z");
    let run_actor = bench.stage.enter();
    assert!(run_actor.begins().contains("Run checks and ask Grace."));
    let run_session_id = bench
        .now()
        .sessions
        .iter()
        .find(|s| matches!(s.role, Role::Run { automation, .. } if automation == automation_id))
        .expect("run session created")
        .id;

    // The `Role::Run` session starts a worker AND asks Grace a question.
    run_actor
        .calls(
            "start_worker",
            json!({"project": "decoder", "task": "Inspect checksum"}),
        )
        .unwrap();
    run_actor
        .calls(
            "send_message",
            json!({"to": "Grace", "kind": "question", "text": "Is v2 ready?"}),
        )
        .unwrap();
    run_actor.ends(Outcome::Completed);
    run_actor.leaves();

    let worker = bench.stage.enter();
    let worker_input = worker.begins();
    let grace_actor = bench.stage.enter();
    let grace_input = grace_actor.begins();
    let (worker, grace_actor) = if worker_input.contains("Inspect checksum") {
        (worker, grace_actor)
    } else {
        assert!(grace_input.contains("Inspect checksum"), "{grace_input}");
        (grace_actor, worker)
    };

    // Verify worker's parent & superior point to `run_session_id`, not `ada_home`.
    let wb = bench.now();
    let worker_session = wb
        .sessions
        .iter()
        .find(|s| s.title.starts_with("Inspect checksum"))
        .unwrap();
    assert_eq!(worker_session.parent(), Some(run_session_id));
    assert_eq!(
        wb.superior(worker_session),
        Some(Party::Session(run_session_id))
    );

    // Worker reports and Grace replies: BOTH must restart and arrive at `run_session_id`, NEVER
    // `ada_home`!
    worker.finishes(true);
    let question_id = bench
        .now()
        .messages
        .iter()
        .find(|m| m.kind == Kind::Question && m.from == Party::Session(run_session_id))
        .unwrap()
        .id;
    grace_actor
        .calls(
            "reply",
            json!({"message": question_id.0, "text": "Yes, v2 is ready."}),
        )
        .unwrap();
    grace_actor.ends(Outcome::Completed);

    let resumed_run = bench.stage.enter();
    let mut received = String::new();
    while !(received.contains("kind=\"report\"") && received.contains("Yes, v2 is ready.")) {
        received += &resumed_run.begins();
        resumed_run.ends(Outcome::Completed);
    }
    a_while();
    assert!(
        ada_home.is_left_alone(),
        "primary Home must not receive worker report or reply meant for Role::Run"
    );
}
