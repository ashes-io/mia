//! Template-driven auto-generated bots, `ProjectCommand::Say`, `@`-mention routing, bot-owned
//! local merges (`merge_worker` / `discard_worker` and mission auto-merge), and `Unlimited` limits.

use std::collections::HashSet;

use jiff::Timestamp;
use mia_domain::*;
use mia_language::Language;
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

fn assert_gender_matched_name_and_portrait(
    name: &str,
    portrait: Portrait,
    language: Language,
) -> (Gender, Person) {
    let Portrait::Drawn(Character::Person(person)) = portrait else {
        panic!("expected a drawn Person portrait for `{name}`, got {portrait:?}");
    };
    let gender = person.gender();
    let pool: HashSet<_> = language.given_names(gender).collect();
    assert!(
        pool.contains(name),
        "expected `{name}` to belong to {:?} pool of {}",
        gender,
        language.tag()
    );
    (gender, person)
}

#[test]
fn project_say_on_untrusted_refuses_and_on_trusted_auto_spawns_gender_matched_tech_lead() {
    let bench = Bench::new();
    set_window_language(&bench, "zh-Hans");

    let untrusted = bench.project("untrusted", false);
    assert_eq!(
        bench.tries(ProjectCommand::Say {
            project: untrusted,
            words: "看看代码".into(),
        }),
        Err(Obstacle::NotTrusted.into())
    );
    assert!(bench.now().bots.is_empty());
    assert!(bench.now().sessions.is_empty());

    let project = bench.repository("decoder");
    assert_eq!(
        bench.tries(ProjectCommand::Say {
            project,
            words: "   ".into(),
        }),
        Err(Refused::Empty)
    );

    // First user message in a trusted project with 0 bots and 0 teams auto-creates a gender-matched
    // Chinese Tech Lead coordinator + Home session and launches the turn.
    bench.does(ProjectCommand::Say {
        project,
        words: Words {
            text: "实现高性能解码器".into(),
            pictures: Vec::new(),
            wish: Some(WishedMission {
                formation: Formation::Swarm,
                team: None,
            }),
        },
    });

    let home_actor = bench.stage.enter();
    let wb = bench.now();
    assert_eq!(wb.bots.len(), 1);
    assert_eq!(wb.sessions.len(), 1);
    let lead_bot = &wb.bots[0];
    let home = &wb.sessions[0];
    assert_eq!(
        home.role,
        Role::Home(Space::in_project(lead_bot.id, project))
    );
    assert_eq!(lead_bot.position, "技术领队");
    assert_eq!(home.title, lead_bot.name);
    assert_eq!(home.position.as_deref(), Some("技术领队"));
    assert_eq!(home.template.as_deref(), Some("tech-lead"));
    assert_eq!(home.portrait, Some(lead_bot.portrait));
    assert_gender_matched_name_and_portrait(&lead_bot.name, lead_bot.portrait, Language::ZH_HANS);

    let instructions = &home_actor.setup.instructions;
    assert!(instructions.contains("<templates>"), "{instructions}");
    assert!(
        instructions.contains("`frontend-engineer`"),
        "{instructions}"
    );
    assert!(
        instructions.contains("`security-auditor`"),
        "{instructions}"
    );
    assert!(instructions.contains("merge_worker"), "{instructions}");
    assert!(!instructions.contains('{'), "{instructions}");

    let prompt = home_actor.begins();
    assert!(prompt.contains("实现高性能解码器"), "{prompt}");
    assert!(prompt.contains("formation `swarm`"), "{prompt}");

    // Sending a second message while the coordinator is busy reuses the same bot & Home and queues cleanly.
    bench.does(ProjectCommand::Say {
        project,
        words: "顺便补上基准测试".into(),
    });
    assert_eq!(bench.now().bots.len(), 1);
    assert_eq!(
        queue(bench.now().session(home.id).unwrap()),
        [("顺便补上基准测试", PromptState::Waiting)]
    );
    home_actor.ends(Outcome::Completed);
    assert_eq!(home_actor.does(), "顺便补上基准测试");

    // In `ja` UI locale, auto-generated names use the 3-8 letter ASCII English name pool while
    // positions and jobs localize to Japanese and Identity instructions stay in verbatim English.
    set_window_language(&bench, "ja");
    let second_project = bench.repository("encoder");
    bench.does(ProjectCommand::Say {
        project: second_project,
        words: "Build encoder".into(),
    });
    let en_actor = bench.stage.enter();
    let wb = bench.now();
    let en_bot = wb
        .bots
        .iter()
        .find(|b| b.id != lead_bot.id)
        .expect("second project coordinator created");
    assert!(
        en_bot.name.chars().all(|c| c.is_ascii_alphabetic())
            && (3..=8).contains(&en_bot.name.len()),
        "expected ASCII English name, got {}",
        en_bot.name
    );
    assert_eq!(en_bot.position, "テックリード");
    assert!(
        en_actor
            .setup
            .instructions
            .contains("You turn a broad goal into well-cut slices"),
        "{}",
        en_actor.setup.instructions
    );
    assert_gender_matched_name_and_portrait(&en_bot.name, en_bot.portrait, Language::EN);
    assert_eq!(en_actor.does(), "Build encoder");
    en_actor.ends(Outcome::Completed);

    // `@エンジニア` in `ja` locale spawns a Japanese-positioned `builder` specialist.
    bench.does(ProjectCommand::Say {
        project: second_project,
        words: "@エンジニア エンコーダを実装して".into(),
    });
    let ja_builder = bench.stage.enter();
    assert_eq!(ja_builder.does(), "@エンジニア エンコーダを実装して");
    let ja_builder_bot = bench
        .now()
        .bots
        .iter()
        .find(|b| b.position == "エンジニア")
        .expect("Japanese builder bot spawned")
        .clone();
    assert_gender_matched_name_and_portrait(
        &ja_builder_bot.name,
        ja_builder_bot.portrait,
        Language::EN,
    );
    ja_builder.ends(Outcome::Completed);
}

#[test]
fn workers_and_mission_members_auto_generate_from_builtin_and_custom_templates_and_diversify_judges()
 {
    let bench = Bench::new();
    let custom_simd = BotTemplate {
        id: "rust-simd".into(),
        position: "SIMD性能专家".into(),
        duty: Duty::Build,
        job: "Optimizes SIMD vector decoding loops.".into(),
        identity: "Always benchmark SIMD vector throughput.".into(),
        agent: Some(agent_of(SUPPLE)),
        builtin: false,
    };
    let mut tpl_settings = TemplateSettings::default();
    tpl_settings.language = Some("zh-Hans".into());
    tpl_settings.upsert_custom(custom_simd);
    bench.does(Command::Set {
        name: TemplateSettings::NAME.into(),
        value: json!(tpl_settings),
    });

    let project = bench.repository("decoder");
    let project_path = bench.folder.path().join("decoder");
    bench.does(ProjectCommand::Say {
        project,
        words: "重构前端与底层SIMD解码并完成安全审计".into(),
    });

    let lead = bench.stage.enter();
    assert_eq!(lead.agent, SCRIPTED);
    assert!(
        lead.setup.instructions.contains("`rust-simd`")
            && lead.setup.instructions.contains("SIMD性能专家"),
        "{}",
        lead.setup.instructions
    );
    lead.begins();

    // 1. `start_worker` with explicit built-in `template` + `start_worker` with automatic task affinity.
    lead.calls(
        "start_worker",
        json!({
            "project": "decoder",
            "task": "Rebuild the responsive pane layout",
            "template": "frontend-engineer",
        }),
    )
    .unwrap();
    lead.calls(
        "start_worker",
        json!({
            "project": "decoder",
            "task": "排查信任边界、密钥与外部注入安全漏洞",
        }),
    )
    .unwrap();

    let w1 = bench.stage.enter();
    let w2 = bench.stage.enter();
    let wb = bench.now();
    let workers: Vec<_> = wb.sessions.iter().filter(|s| s.is_worker()).collect();
    assert_eq!(workers.len(), 2);

    let mut seen_names: HashSet<String> = HashSet::from([wb.bots[0].name.clone()]);
    let mut seen_portraits: HashSet<Portrait> = HashSet::from([wb.bots[0].portrait]);
    for worker in &workers {
        let portrait = worker.portrait.expect("worker has auto-generated portrait");
        assert_gender_matched_name_and_portrait(&worker.title, portrait, Language::ZH_HANS);
        assert!(
            seen_names.insert(worker.title.clone()),
            "duplicate name {}",
            worker.title
        );
        assert!(
            seen_portraits.insert(portrait),
            "duplicate portrait {portrait:?}"
        );
    }
    let fe = workers
        .iter()
        .find(|s| s.template.as_deref() == Some("frontend-engineer"))
        .expect("frontend-engineer worker");
    assert_eq!(fe.position.as_deref(), Some("前端工程师"));
    let fe_instructions = bench.engine.instructions(fe.id).wait().unwrap().text;
    assert!(
        fe_instructions.contains("interfaces that feel calm, crisp and immediate"),
        "{fe_instructions}"
    );

    let sec = workers
        .iter()
        .find(|s| s.template.as_deref() == Some("security-auditor"))
        .expect("affinity-matched security-auditor worker");
    assert_eq!(sec.position.as_deref(), Some("安全审计员"));
    let sec_instructions = bench.engine.instructions(sec.id).wait().unwrap().text;
    assert!(
        sec_instructions.contains("trace trust boundaries, credentials, sandboxes"),
        "{sec_instructions}"
    );

    for actor in [w1, w2] {
        actor.begins();
        actor
            .calls("report", json!({"succeeded": true, "text": "Checked."}))
            .unwrap();
        actor.ends(Outcome::Completed);
        actor.leaves();
    }
    lead.ends(Outcome::Completed);
    let _reports = lead.begins();

    // 2. Mission (`Swarm`, so every build part has an automatic `Review` gate) with no per-mission team:
    // custom template `rust-simd` runs on its preferred `SUPPLE` agent, and the auto-spawned
    // `Review` judge diversifies onto a different agent (`SCRIPTED` or `OTHER`).
    lead.calls(
        "create_item",
        json!({"title": "SIMD decoder", "done_means": "simd.rs merged into main."}),
    )
    .unwrap();
    lead.calls("begin_mission", json!({"item": 1, "formation": "swarm"}))
        .unwrap();
    let lead = if bench.now().proposals.is_empty() {
        let renewed = bench.renewed(lead);
        let _ = renewed.begins();
        renewed
    } else {
        lead.ends(Outcome::Completed);
        bench.does(as_proposed(&bench.now().proposals[0]));
        let renewed = bench.stage.enter();
        let _ = renewed.begins();
        renewed
    };

    lead.calls(
        "add_part",
        json!({"title": "SIMD kernel", "done_means": "simd.rs exists.", "owns": ["simd.rs"]}),
    )
    .unwrap();
    lead.calls(
        "add_member",
        json!({
            "name": "simd",
            "duty": "build",
            "item": 2,
            "task": "Write simd.rs vector loop.",
            "template": "rust-simd",
        }),
    )
    .unwrap();
    lead.ends(Outcome::Completed);

    let builder = bench.stage.enter();
    assert_eq!(
        builder.agent, SUPPLE,
        "custom template agent preference honored without a per-mission team"
    );
    assert!(
        builder
            .setup
            .instructions
            .contains("Always benchmark SIMD vector throughput."),
        "{}",
        builder.setup.instructions
    );
    let builder_folder = builder.setup.folder.path().to_owned();
    builder.begins();
    write(
        &builder_folder,
        &[("simd.rs", "pub fn simd_decode() -> u32 { 42 }\n")],
    );
    builder
        .calls(
            "report",
            json!({"succeeded": true, "text": "Implemented simd.rs."}),
        )
        .unwrap();
    builder.ends(Outcome::Completed);
    builder.leaves();

    let wb = bench.now();
    let mission = &wb.missions[0];
    let builder_member = &mission.members[0];
    let builder_session = wb.session(builder_member.session).unwrap();
    assert_eq!(builder_session.position.as_deref(), Some("SIMD性能专家"));
    assert_eq!(builder_session.template.as_deref(), Some("rust-simd"));
    assert_eq!(builder_session.portrait, Some(builder_member.portrait));
    assert_gender_matched_name_and_portrait(
        &builder_session.title,
        builder_member.portrait,
        Language::ZH_HANS,
    );

    // Auto-spawned Review judge runs on a DIFFERENT agent from `SUPPLE` and gets a gender-matched
    // Review template identity & portrait.
    let judge = bench.stage.enter();
    assert_ne!(
        judge.agent, SUPPLE,
        "judge diversifies away from builder's agent without a per-mission team"
    );
    let judge_prompt = judge.begins();
    assert!(
        judge_prompt.contains("Judge the work on #2"),
        "{judge_prompt}"
    );
    let wb = bench.now();
    let judge_member = wb.missions[0]
        .members
        .iter()
        .find(|m| m.duty == Duty::Review)
        .expect("review judge member");
    let judge_session = wb.session(judge_member.session).unwrap();
    assert_eq!(judge_session.portrait, Some(judge_member.portrait));
    assert!(
        matches!(
            judge_session.template.as_deref(),
            Some("reviewer" | "design-critic")
        ),
        "unexpected judge template: {:?}",
        judge_session.template
    );
    assert_gender_matched_name_and_portrait(
        &judge_session.title,
        judge_member.portrait,
        Language::ZH_HANS,
    );

    judge
        .calls(
            "judge",
            json!({"item": 2, "passed": true, "checked": "Verified simd_decode returns 42."}),
        )
        .unwrap();
    judge.ends(Outcome::Completed);
    judge.leaves();

    let joined_mail = lead.begins();
    assert!(joined_mail.contains("#2 is done"), "{joined_mail}");
    let ended_msg = lead.calls("end_mission", json!({"reached": true})).unwrap();
    assert!(ended_msg.contains("merged"), "{ended_msg}");
    assert!(ended_msg.contains("#1 is now done"), "{ended_msg}");
    lead.ends(Outcome::Completed);
    lead.leaves();

    // Mission auto-merged cleanly into `main`, recorded `Fate::Merged` + `merged_commit`, and left
    // zero user-blocking `NeedsYou` items!
    let wb = bench.sees(|wb| {
        wb.missions.first().is_some_and(|m| {
            m.state() == MissionState::Over(Ending::Reached)
                && m.landing
                    .and_then(|id| wb.session(id))
                    .and_then(|s| s.landing.as_ref())
                    .is_some_and(|l| l.state == LandingState::Decided(Fate::Merged))
        })
    });
    let landing_session = wb.session(wb.missions[0].landing.unwrap()).unwrap();
    let landing = landing_session.landing.as_ref().unwrap();
    assert!(landing.merged_commit.is_some());
    assert_eq!(landing.target_branch.as_deref(), Some("main"));
    assert_eq!(
        git(&project_path, &["show", "main:simd.rs"]),
        "pub fn simd_decode() -> u32 { 42 }"
    );
    assert!(wb.overview(None, Timestamp::now()).needs_you.is_empty());
}

#[test]
fn mention_routing_in_project_say_targets_specialist_templates_and_active_generated_bots() {
    let bench = Bench::new();
    set_window_language(&bench, "zh-Hans");
    let project = bench.repository("decoder");

    // `@安全审计员 ...` on a fresh project resolves the mention first and routes directly to an
    // auto-generated `security-auditor` specialist without eagerly spawning an unused `tech-lead`.
    bench.does(ProjectCommand::Say {
        project,
        words: "@安全审计员 检查一下鉴权边界".into(),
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
    assert_eq!(auditor.does(), "@安全审计员 检查一下鉴权边界");

    let wb = bench.now();
    assert_eq!(
        wb.bots.len(),
        1,
        "only the mentioned security-auditor is spawned before an unmentioned message"
    );
    let auditor_session = wb
        .sessions
        .iter()
        .find(|s| s.template.as_deref() == Some("security-auditor"))
        .expect("security auditor session")
        .clone();
    assert_eq!(auditor_session.position.as_deref(), Some("安全审计员"));
    let auditor_name = auditor_session.title.clone();

    // Mentioning `@<GeneratedAuditorName>` routes back to the same specialist without spawning another bot.
    bench.does(ProjectCommand::Say {
        project,
        words: format!("@{auditor_name} 再检查一下 token 过期").into(),
    });
    assert_eq!(
        auditor.does(),
        format!("@{auditor_name} 再检查一下 token 过期")
    );
    assert_eq!(bench.now().bots.len(), 1);

    // Unmentioned message spawns and routes to the project's `tech-lead` coordinator.
    bench.does(ProjectCommand::Say {
        project,
        words: "把修复方案拆一下".into(),
    });
    let coordinator = bench.stage.enter();
    assert!(
        coordinator.setup.instructions.contains("merge_worker"),
        "{}",
        coordinator.setup.instructions
    );
    assert_eq!(coordinator.does(), "把修复方案拆一下");
    assert_eq!(bench.now().bots.len(), 2);
}

#[test]
fn bot_owned_merge_and_discard_worker_land_changes_without_pestering_user_and_surface_conflicts() {
    let bench = Bench::new();
    set_window_language(&bench, "en");
    let project = bench.repository("decoder");
    let project_path = bench.folder.path().join("decoder");

    bench.does(ProjectCommand::Say {
        project,
        words: "Add codec and clean up".into(),
    });
    let lead = bench.stage.enter();
    lead.begins();

    lead.calls(
        "create_item",
        json!({"title": "Codec", "done_means": "codec.rs on main."}),
    )
    .unwrap();
    lead.calls(
        "start_worker",
        json!({
            "project": "decoder",
            "task": "Write codec.rs",
            "item": 1,
            "template": "builder",
        }),
    )
    .unwrap();
    lead.calls(
        "start_worker",
        json!({
            "project": "decoder",
            "task": "Spike throwaway idea",
            "template": "researcher",
        }),
    )
    .unwrap();

    let first_actor = bench.stage.enter();
    let second_actor = bench.stage.enter();
    let wb = bench.now();
    let builder_session = wb
        .sessions
        .iter()
        .find(|s| s.template.as_deref() == Some("builder"))
        .unwrap()
        .clone();
    let spike_session = wb
        .sessions
        .iter()
        .find(|s| s.template.as_deref() == Some("researcher"))
        .unwrap()
        .clone();
    let builder_wt_folder = builder_session.worktree.as_ref().unwrap().folder.clone();
    let (w1, w2) = if first_actor.setup.folder.path() == builder_wt_folder {
        (first_actor, second_actor)
    } else {
        (second_actor, first_actor)
    };

    let w1_folder = w1.setup.folder.path().to_owned();
    let w2_folder = w2.setup.folder.path().to_owned();
    w1.begins();
    write(&w1_folder, &[("codec.rs", "pub fn decode() -> u8 { 7 }\n")]);
    w1.calls(
        "report",
        json!({"succeeded": true, "text": "Wrote codec.rs."}),
    )
    .unwrap();
    w1.ends(Outcome::Completed);
    w1.leaves();

    w2.begins();
    write(&w2_folder, &[("spike.txt", "throwaway\n")]);
    w2.calls(
        "report",
        json!({"succeeded": true, "text": "Spike finished."}),
    )
    .unwrap();
    w2.ends(Outcome::Completed);
    w2.leaves();

    lead.ends(Outcome::Completed);
    let _reports = lead.begins();
    lead.ends(Outcome::Completed);

    // Even after the Lead ends its turn, routine finished workers stay `WithBot` and NEVER pester
    // `Overview.needs_you`!
    eventually(|| {
        let wb = bench.now();
        wb.session(builder_session.id)
            .and_then(|s| s.landing.as_ref())
            .is_some_and(|l| l.state == LandingState::WithBot)
            && wb
                .session(spike_session.id)
                .and_then(|s| s.landing.as_ref())
                .is_some_and(|l| l.state == LandingState::WithBot)
    });
    assert!(
        bench
            .now()
            .overview(None, Timestamp::now())
            .needs_you
            .is_empty()
    );

    // Lead merges `builder_session` via `merge_worker` and discards `spike_session` via `discard_worker`.
    bench.does(ProjectCommand::Say {
        project,
        words: "Merge codec and drop the spike".into(),
    });
    assert_eq!(lead.begins(), "Merge codec and drop the spike");
    let overview = lead.calls("overview", json!({})).unwrap();
    assert!(
        overview.contains("ready for `merge_worker` or `discard_worker`"),
        "{overview}"
    );
    assert!(
        !overview.contains("waiting for the user to decide"),
        "{overview}"
    );
    let merged_reply = lead
        .calls(
            "merge_worker",
            json!({
                "worker": builder_session.title,
                "message": "Add decode()",
            }),
        )
        .unwrap();
    assert!(merged_reply.contains("merged"), "{merged_reply}");
    let discarded_reply = lead
        .calls(
            "discard_worker",
            json!({
                "worker": spike_session.title,
            }),
        )
        .unwrap();
    assert!(discarded_reply.contains("discarded"), "{discarded_reply}");
    lead.calls("update_item", json!({"item": 1, "state": "done"}))
        .unwrap();
    lead.ends(Outcome::Completed);

    let wb = bench.now();
    let merged_landing = wb
        .session(builder_session.id)
        .unwrap()
        .landing
        .as_ref()
        .unwrap();
    assert_eq!(merged_landing.state, LandingState::Decided(Fate::Merged));
    assert!(merged_landing.merged_commit.is_some());
    assert_eq!(merged_landing.target_branch.as_deref(), Some("main"));
    assert_eq!(
        wb.session(spike_session.id)
            .unwrap()
            .landing
            .as_ref()
            .unwrap()
            .state,
        LandingState::Decided(Fate::Discarded)
    );
    assert_eq!(
        git(&project_path, &["show", "main:codec.rs"]),
        "pub fn decode() -> u8 { 7 }"
    );
    assert!(!project_path.join("spike.txt").exists());
    wait_until(|| !w1_folder.exists() && !w2_folder.exists());

    // Conflicting worker changes return a clear conflict error from `merge_worker` without losing work.
    bench.does(ProjectCommand::Say {
        project,
        words: "Change decode return value".into(),
    });
    assert_eq!(lead.begins(), "Change decode return value");
    lead.calls(
        "start_worker",
        json!({
            "project": "decoder",
            "task": "Return 99 from decode",
            "template": "systems-engineer",
        }),
    )
    .unwrap();
    let w3 = bench.stage.enter();
    let w3_id = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.template.as_deref() == Some("systems-engineer"))
        .unwrap()
        .id;
    let w3_name = bench.now().session(w3_id).unwrap().title.clone();
    let w3_folder = w3.setup.folder.path().to_owned();
    w3.begins();
    write(
        &w3_folder,
        &[("codec.rs", "pub fn decode() -> u8 { 99 }\n")],
    );
    w3.calls(
        "report",
        json!({"succeeded": true, "text": "Updated to 99."}),
    )
    .unwrap();
    w3.ends(Outcome::Completed);
    w3.leaves();

    // Advance `main` with a conflicting change on `codec.rs`.
    write(
        &project_path,
        &[("codec.rs", "pub fn decode() -> u8 { 11 }\n")],
    );
    git(&project_path, &["add", "codec.rs"]);
    git(
        &project_path,
        &["commit", "-q", "-m", "Conflicting main change"],
    );

    lead.ends(Outcome::Completed);
    let _report3 = lead.begins();
    let conflict_err = lead
        .calls(
            "merge_worker",
            json!({
                "worker": w3_name,
                "message": "Return 99",
            }),
        )
        .unwrap_err();
    assert!(
        conflict_err.contains("both sides have changed") || conflict_err.contains("codec.rs"),
        "{conflict_err}"
    );
    let wb = bench.now();
    let w3_landing = wb
        .session(w3_id)
        .and_then(|s| s.landing.as_ref())
        .expect("landing initialized with conflict hurdle");
    assert!(matches!(w3_landing.hurdle, Some(Hurdle::Conflicts(_))));
    assert!(
        w3_folder.join("codec.rs").exists(),
        "conflicting worktree preserved"
    );
    lead.ends(Outcome::Completed);
}

#[test]
fn unlimited_limits_never_halt_missions_chains_or_concurrent_sessions() {
    let bench = Bench::new();
    bench.does(Command::Set {
        name: Limits::NAME.into(),
        value: json!(Limits::unlimited()),
    });
    bench.does(Command::Set {
        name: MissionSettings::NAME.into(),
        value: json!(MissionSettings {
            limits: MissionLimits::unlimited(),
            duties: Vec::new(),
        }),
    });

    let project = bench.repository("decoder");
    bench.does(ProjectCommand::Say {
        project,
        words: "Run parallel workers under unlimited caps".into(),
    });
    let lead = bench.stage.enter();
    lead.begins();

    for nth in 1..=5 {
        lead.calls(
            "start_worker",
            json!({
                "project": "decoder",
                "task": format!("Parallel investigation {nth}"),
                "template": "researcher",
            }),
        )
        .unwrap();
    }

    // All 5 workers launch simultaneously because `Limits.sessions == None` (unlimited).
    let actors: Vec<_> = (0..5).map(|_| bench.stage.enter()).collect();
    for actor in actors {
        actor.begins();
        actor
            .calls("report", json!({"succeeded": true, "text": "Done."}))
            .unwrap();
        actor.tell(Update::Entry(Entry::Ended {
            outcome: Outcome::Completed,
            usage: Some(Usage {
                input: 1_000_000_000,
                cached: 0,
                output: 1_000_000_000,
            }),
        }));
        actor.tell(Update::Signal(Signal::Ended(Outcome::Completed)));
        actor.leaves();
    }
    lead.ends(Outcome::Completed);
    let mail = lead.begins();
    assert_eq!(mail.matches("kind=\"report\"").count(), 5);
    lead.ends(Outcome::Completed);
    assert!(
        bench
            .now()
            .overview(None, Timestamp::now())
            .needs_you
            .is_empty()
    );
}

#[test]
fn mission_auto_merge_conflict_preserves_branch_and_surfaces_hurdle_as_undecided() {
    let bench = Bench::new();
    set_window_language(&bench, "en");
    let project = bench.repository("decoder");
    let project_path = bench.folder.path().join("decoder");
    write(
        &project_path,
        &[("shared.rs", "pub fn val() -> u32 { 1 }\n")],
    );
    git(&project_path, &["add", "shared.rs"]);
    git(&project_path, &["commit", "-q", "-m", "Add shared.rs"]);

    bench.does(ProjectCommand::Say {
        project,
        words: "Update shared.rs in a mission".into(),
    });
    let lead = bench.stage.enter();
    lead.begins();
    lead.calls(
        "create_item",
        json!({"title": "Update shared", "done_means": "shared.rs updated."}),
    )
    .unwrap();
    lead.calls(
        "begin_mission",
        json!({"item": 1, "formation": "orchestrator"}),
    )
    .unwrap();
    let lead = if bench.now().proposals.is_empty() {
        let renewed = bench.renewed(lead);
        let _ = renewed.begins();
        renewed
    } else {
        lead.ends(Outcome::Completed);
        bench.does(as_proposed(&bench.now().proposals[0]));
        let renewed = bench.stage.enter();
        let _ = renewed.begins();
        renewed
    };

    lead.calls(
        "add_part",
        json!({"title": "Change val", "done_means": "val returns 2.", "owns": ["shared.rs"]}),
    )
    .unwrap();
    lead.calls(
        "add_member",
        json!({
            "name": "editor",
            "duty": "build",
            "item": 2,
            "task": "Update shared.rs to return 2.",
            "template": "builder",
        }),
    )
    .unwrap();
    lead.ends(Outcome::Completed);

    let builder = bench.stage.enter();
    let builder_folder = builder.setup.folder.path().to_owned();
    builder.begins();
    write(
        &builder_folder,
        &[("shared.rs", "pub fn val() -> u32 { 2 }\n")],
    );
    builder
        .calls(
            "report",
            json!({"succeeded": true, "text": "Updated shared.rs."}),
        )
        .unwrap();
    builder.ends(Outcome::Completed);
    builder.leaves();

    let report = lead.begins();
    assert!(report.contains("Updated shared.rs."), "{report}");
    lead.calls("update_item", json!({"item": 2, "state": "done"}))
        .unwrap();
    bench.sees_done(2);

    // Advance `main` with a conflicting edit before closing the mission.
    write(
        &project_path,
        &[("shared.rs", "pub fn val() -> u32 { 3 }\n")],
    );
    git(&project_path, &["add", "shared.rs"]);
    git(
        &project_path,
        &["commit", "-q", "-m", "Conflicting main update"],
    );

    let ended_reply = lead.calls("end_mission", json!({"reached": true})).unwrap();
    assert!(ended_reply.contains("could not merge"), "{ended_reply}");
    lead.ends(Outcome::Completed);
    lead.leaves();

    let wb = bench.sees(|wb| {
        wb.missions.first().is_some_and(|m| {
            m.state() == MissionState::Over(Ending::Reached)
                && m.landing
                    .and_then(|id| wb.session(id))
                    .is_some_and(Session::is_undecided)
        })
    });
    let landing_session = wb.session(wb.missions[0].landing.unwrap()).unwrap();
    let landing = landing_session.landing.as_ref().unwrap();
    assert!(matches!(landing.hurdle, Some(Hurdle::Conflicts(_))));
    let mission_wt = landing_session
        .worktree
        .as_ref()
        .expect("mission worktree preserved");
    assert!(
        mission_wt.path.join("shared.rs").exists(),
        "mission worktree preserved on conflict"
    );
}

#[test]
fn generalist_templates_win_without_specialist_keywords_and_ascii_keywords_respect_word_boundaries()
{
    let bench = Bench::new();
    set_window_language(&bench, "en");
    let project = bench.repository("voxel");

    bench.does(ProjectCommand::Say {
        project,
        words: "Add voxel engine features".into(),
    });
    let lead = bench.stage.enter();
    lead.begins();

    // Words containing "ui" ("build", "suite", "require") or "lock" ("block", "clock") inside
    // larger words must not false-match `frontend-engineer` ("ui") or `systems-engineer` ("lock").
    lead.calls(
        "start_worker",
        json!({
            "project": "voxel",
            "task": "Build voxel block clock math and run required test suite",
        }),
    )
    .unwrap();
    let w1 = bench.stage.enter();
    let w1_tpl = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.is_worker())
        .and_then(|s| s.template.clone());
    assert_eq!(w1_tpl.as_deref(), Some("builder"));
    w1.begins();
    w1.calls("report", json!({"succeeded": true, "text": "Done."}))
        .unwrap();
    w1.ends(Outcome::Completed);
    w1.leaves();
    lead.ends(Outcome::Completed);
    let _ = lead.begins();

    // What is said after the first paragraph, such as what to leave alone, does not count.
    // In a workflow mission without explicit template IDs, neutral prompts default to each duty's
    // generalist template (`researcher`, `reviewer`, `qa-engineer`, `acceptance-auditor`), while
    // domain-specific prompts select the matching specialist template.
    lead.calls(
        "create_item",
        json!({"title": "Pipeline", "done_means": "All stages checked."}),
    )
    .unwrap();
    let script = r#"
agent("Inspect output format without changing new code.", duty="explore")
agent("Check persistence logic changes for user accounts.", duty="review")
agent("Verify all cases hold end-to-end.", duty="challenge")
agent("Verify all checks pass cleanly without new warnings.", duty="audit")
agent("Triage duplicate issue labels.", duty="explore")
agent("Clarify PRD requirements and acceptance criteria.", duty="explore")
agent("Add REST API endpoint and SQL migration.", duty="build")
agent("Fix GitHub Actions Docker CI pipeline.", duty="build")
agent("Update README changelog documentation.", duty="build")
agent("Prepare semver release package.", duty="build")
agent("Check UI layout contrast and typography.", duty="review")
agent("Audit auth token trust boundaries and secret leaks.", duty="audit")
agent("Mend the parser.\n\nLeave the README and all other documentation alone.", duty="build")
"#;
    lead.calls(
        "begin_mission",
        json!({"item": 1, "formation": "workflow", "script": script}),
    )
    .unwrap();
    lead.ends(Outcome::Completed);
    bench.does(as_proposed(&bench.now().proposals[0]));

    let expected = [
        "researcher",
        "reviewer",
        "qa-engineer",
        "acceptance-auditor",
        "issue-sorter",
        "spec-analyst",
        "backend-engineer",
        "devops-engineer",
        "docs-keeper",
        "release-manager",
        "design-critic",
        "security-auditor",
        "builder",
    ];
    for (idx, wanted_tpl) in expected.into_iter().enumerate() {
        let member_actor = bench.stage.enter();
        let _ = member_actor.begins();
        let wb = bench.now();
        let member = &wb.missions[0].members[idx];
        let session = wb.session(member.session).unwrap();
        assert_eq!(
            session.template.as_deref(),
            Some(wanted_tpl),
            "stage {idx} expected `{wanted_tpl}`, got {:?} (position {:?})",
            session.template,
            session.position
        );
        member_actor
            .calls("report", json!({"succeeded": true, "text": "ok"}))
            .unwrap();
        member_actor.ends(Outcome::Completed);
        member_actor.leaves();
    }
}

#[test]
fn archiving_a_project_coordinator_or_specialist_spawns_fresh_sessions_and_ignores_archived_mentions()
 {
    let bench = Bench::new();
    set_window_language(&bench, "zh-Hans");
    let project = bench.repository("decoder");

    bench.does(ProjectCommand::Say {
        project,
        words: "搭好架构骨架".into(),
    });
    let first_lead = bench.stage.enter();
    assert_eq!(first_lead.does(), "搭好架构骨架");
    let first_lead_id = bench.now().sessions[0].id;
    let first_lead_name = bench.now().session(first_lead_id).unwrap().title.clone();

    // Spawn a `security-auditor` specialist via `@`-mention, then archive both.
    bench.does(ProjectCommand::Say {
        project,
        words: "@安全审计员 检查密钥处理".into(),
    });
    let first_auditor = bench.stage.enter();
    assert_eq!(first_auditor.does(), "@安全审计员 检查密钥处理");
    let first_auditor_id = bench
        .now()
        .sessions
        .iter()
        .find(|s| s.template.as_deref() == Some("security-auditor"))
        .unwrap()
        .id;
    let first_auditor_name = bench.now().session(first_auditor_id).unwrap().title.clone();

    for id in [first_lead_id, first_auditor_id] {
        bench.does(SessionCommand::Archive {
            session: id,
            archived: true,
        });
    }
    first_lead.leaves();
    first_auditor.leaves();
    bench.sees(|wb| {
        [first_lead_id, first_auditor_id].iter().all(|id| {
            wb.session(*id)
                .is_some_and(|s| s.archived && !s.state.has_program())
        })
    });

    // Next `ProjectCommand::Say` spawns a fresh unarchived `tech-lead` coordinator while keeping
    // the archived coordinator readable by ID with its transcript intact.
    bench.does(ProjectCommand::Say {
        project,
        words: "继续推进第二阶段".into(),
    });
    let second_lead = bench.stage.enter();
    assert_eq!(second_lead.does(), "继续推进第二阶段");

    let wb = bench.now();
    let old_lead = wb
        .session(first_lead_id)
        .expect("archived coordinator still readable by id");
    assert!(old_lead.archived);
    assert!(!bench.transcript(first_lead_id).is_empty());

    let active_leads: Vec<_> = wb
        .sessions
        .iter()
        .filter(|s| !s.archived && s.template.as_deref() == Some("tech-lead"))
        .collect();
    assert_eq!(active_leads.len(), 1);
    let second_lead_id = active_leads[0].id;
    assert_ne!(second_lead_id, first_lead_id);
    assert_ne!(active_leads[0].title, first_lead_name);

    // Mentioning the archived specialist's name does NOT match or wake the archived session; it
    // falls through to the active coordinator.
    bench.does(ProjectCommand::Say {
        project,
        words: format!("@{first_auditor_name} 还在吗").into(),
    });
    assert_eq!(second_lead.does(), format!("@{first_auditor_name} 还在吗"));
    assert!(bench.now().session(first_auditor_id).unwrap().archived);

    // Mentioning `@安全审计员` again spawns a fresh unarchived specialist session.
    bench.does(ProjectCommand::Say {
        project,
        words: "@安全审计员 复查新代码".into(),
    });
    let second_auditor = bench.stage.enter();
    assert_eq!(second_auditor.does(), "@安全审计员 复查新代码");
    let wb = bench.now();
    assert!(wb.session(first_auditor_id).unwrap().archived);
    let active_auditors: Vec<_> = wb
        .sessions
        .iter()
        .filter(|s| !s.archived && s.template.as_deref() == Some("security-auditor"))
        .collect();
    assert_eq!(active_auditors.len(), 1);
    assert_ne!(active_auditors[0].id, first_auditor_id);
}

#[test]
fn disabled_builtin_templates_are_excluded_from_catalog_routing_and_mentions_and_docs_lands_under_build()
 {
    let bench = Bench::new();
    set_window_language(&bench, "zh-Hans");

    let mut tpl_settings = TemplateSettings::default();
    tpl_settings.set_enabled("frontend-engineer", false);
    tpl_settings.set_enabled("security-auditor", false);
    tpl_settings.set_enabled("tech-lead", false);
    bench.does(Command::Set {
        name: TemplateSettings::NAME.into(),
        value: json!(tpl_settings),
    });

    let project = bench.repository("service");
    let project_path = bench.folder.path().join("service");

    // Disabled built-in `@安全审计员` does not spawn a disabled specialist; it routes to tech-lead.
    bench.does(ProjectCommand::Say {
        project,
        words: "@安全审计员 检查配置".into(),
    });
    let lead = bench.stage.enter();
    assert_eq!(lead.does(), "@安全审计员 检查配置");
    let wb = bench.now();
    assert_eq!(wb.bots.len(), 1);
    assert_eq!(wb.sessions[0].template.as_deref(), Some("tech-lead"));

    let instructions = &lead.setup.instructions;
    assert!(
        instructions.contains("`backend-engineer`"),
        "{instructions}"
    );
    assert!(instructions.contains("`devops-engineer`"), "{instructions}");
    assert!(instructions.contains("`spec-analyst`"), "{instructions}");
    assert!(
        instructions.contains("`acceptance-auditor`"),
        "{instructions}"
    );
    assert!(
        !instructions.contains("`frontend-engineer`"),
        "disabled frontend-engineer must stay out of <templates>: {instructions}"
    );
    assert!(
        !instructions.contains("`security-auditor`"),
        "disabled security-auditor must stay out of <templates>: {instructions}"
    );

    // Auto-matching a UI worker skips disabled `frontend-engineer`, and Mia-specific words
    // (`gpui`, `worktree`) do not force repo-specific routing.
    bench.does(ProjectCommand::Say {
        project,
        words: "启动工作节点".into(),
    });
    lead.begins();
    lead.calls(
        "start_worker",
        json!({
            "project": "service",
            "task": "Rebuild responsive CSS button layout",
        }),
    )
    .unwrap();
    lead.calls(
        "start_worker",
        json!({
            "project": "service",
            "task": "Clean up gpui worktree helper",
        }),
    )
    .unwrap();
    let w1 = bench.stage.enter();
    let w2 = bench.stage.enter();
    let worker_tpls: Vec<_> = bench
        .now()
        .sessions
        .iter()
        .filter(|s| s.is_worker())
        .filter_map(|s| s.template.clone())
        .collect();
    assert!(
        !worker_tpls.iter().any(|id| id == "frontend-engineer"),
        "disabled frontend-engineer must not be auto-selected: {worker_tpls:?}"
    );
    assert!(
        !worker_tpls.iter().any(|id| id == "systems-engineer"),
        "removed repo-specific `worktree` keyword must not trigger systems-engineer: {worker_tpls:?}"
    );
    for actor in [w1, w2] {
        actor.begins();
        actor
            .calls("report", json!({"succeeded": true, "text": "Done."}))
            .unwrap();
        actor.ends(Outcome::Completed);
        actor.leaves();
    }
    lead.ends(Outcome::Completed);
    let _ = lead.begins();

    // `docs-keeper` belongs to `Duty::Build` (`Manner::Changes`), so a mission member assigned to
    // update docs commits and lands cleanly onto `main`.
    lead.calls(
        "create_item",
        json!({"title": "Docs sync", "done_means": "README.md updated on main."}),
    )
    .unwrap();
    lead.calls(
        "begin_mission",
        json!({"item": 1, "formation": "orchestrator"}),
    )
    .unwrap();
    let lead = if bench.now().proposals.is_empty() {
        let renewed = bench.renewed(lead);
        let _ = renewed.begins();
        renewed
    } else {
        lead.ends(Outcome::Completed);
        bench.does(as_proposed(&bench.now().proposals[0]));
        let renewed = bench.stage.enter();
        let _ = renewed.begins();
        renewed
    };
    lead.calls(
        "add_part",
        json!({"title": "Update guide", "done_means": "README.md exists.", "owns": ["README.md"]}),
    )
    .unwrap();
    lead.calls(
        "add_member",
        json!({
            "name": "docs",
            "duty": "build",
            "item": 2,
            "task": "Update README documentation guide.",
        }),
    )
    .unwrap();
    lead.ends(Outcome::Completed);

    let docs_actor = bench.stage.enter();
    let docs_session = bench.now().missions[0]
        .members
        .iter()
        .find_map(|m| bench.now().session(m.session).cloned())
        .expect("docs mission member");
    assert_eq!(docs_session.template.as_deref(), Some("docs-keeper"));
    let docs_folder = docs_actor.setup.folder.path().to_owned();
    docs_actor.begins();
    write(&docs_folder, &[("README.md", "# Service guide\n")]);
    docs_actor
        .calls(
            "report",
            json!({"succeeded": true, "text": "Updated README.md."}),
        )
        .unwrap();
    docs_actor.ends(Outcome::Completed);
    docs_actor.leaves();

    let _ = lead.begins();
    lead.calls("update_item", json!({"item": 2, "state": "done"}))
        .unwrap();
    bench.sees_done(2);
    let ended = lead.calls("end_mission", json!({"reached": true})).unwrap();
    assert!(ended.contains("merged"), "{ended}");
    lead.ends(Outcome::Completed);
    lead.leaves();

    bench.sees(|wb| {
        wb.missions
            .first()
            .is_some_and(|m| m.state() == MissionState::Over(Ending::Reached))
    });
    assert_eq!(
        git(&project_path, &["show", "main:README.md"]),
        "# Service guide"
    );
}

#[test]
fn a_task_is_run_the_way_the_user_wants() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let starts = |words: &str, agent, permission| {
        let id = new_id();
        let started = bench.tries(ProjectCommand::StartSession {
            id,
            project,
            words: words.into(),
            setup: Some(Setup {
                agent: agent_of(agent),
                mode: None,
                permission,
            }),
        });
        started.map(|()| bench.now().session(id).unwrap().clone())
    };
    let all = PermissionMode::FullAccess;
    let session = starts("Make it faster", OTHER, all).unwrap();
    assert_eq!(session.agent, agent_of(OTHER));
    assert_eq!(session.permission, all);
    let workbench = bench.now();
    let bot = workbench.bot(session.bot().unwrap()).unwrap();
    assert_eq!((&bot.agent, bot.permission), (&agent_of(OTHER), all));

    // Whoever is there already keeps their agent.
    let ask = PermissionMode::Ask;
    let line = starts(&format!("@{} Go on", bot.name), SCRIPTED, ask).unwrap();
    assert_eq!(line.agent, agent_of(OTHER));
    assert_eq!(line.permission, ask);

    let unknown = Obstacle::UnknownAgent("nobody's".into());
    assert_eq!(starts("Try it", "nobody's", ask), Err(unknown.into()));
    assert_eq!(bench.now().bots.len(), 1);
}
