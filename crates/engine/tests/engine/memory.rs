//! Three-tier shared memory: project memory shared across bots and workers, structured
//! `read_memory`/`remember` tools, prompt budgets, and zero-restart freshness hints.

use mia_domain::*;
use serde_json::json;
use uuid::Uuid;

use crate::bench::*;

fn acts(entries: &[Entry]) -> Vec<Act> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Act(act) => Some(act.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn project_memory_is_shared_across_bots_new_specialists_and_bounded_on_workers() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let ada = bench.bot("Ada");
    let in_decoder = bench.joins(ada, project);

    let mut project_notes = String::from("# Architecture\n- Head invariant\n");
    for n in 1..=90 {
        project_notes.push_str(&format!("- Fact {n}: decoder pipeline detail.\n"));
    }
    project_notes.push_str("- Tail invariant: always run scripts/check.\n");

    bench.does(ProjectCommand::WriteMemory {
        project,
        topic: None,
        seen: None,
        text: project_notes.clone(),
    });
    bench.does(ProjectCommand::WriteMemory {
        project,
        topic: Some("testing".into()),
        seen: None,
        text: "- All tests run inside Docker.\n".into(),
    });

    // `Engine::project_files` exposes ProjectMemory and ProjectTopic files.
    let files = bench.engine.project_files(project).wait().unwrap();
    assert_eq!(
        files.get(&BotFile::ProjectMemory).map(|w| w.text.as_str()),
        Some(project_notes.as_str())
    );
    assert_eq!(
        files
            .get(&BotFile::ProjectTopic("testing".into()))
            .map(|w| w.text.as_str()),
        Some("- All tests run inside Docker.\n")
    );

    // Bot personal memory stays separate from project memory.
    let ada_space = bench.engine.space_folder(in_decoder).wait().unwrap();
    ada_space
        .write(&BotFile::Memory, None, "- Ada secret preference.\n")
        .unwrap();
    let ada_general = bench.engine.space_folder(space(ada)).wait().unwrap();
    ada_general
        .write(&BotFile::Memory, None, "- Global preference.\n")
        .unwrap();

    // Existing bot in project sees all three tiers + project topic list.
    bench.tell_in(in_decoder, "Start");
    let ada_actor = bench.stage.enter();
    let ada_prompt = &ada_actor.setup.instructions;
    assert!(ada_prompt.contains("<project-memory>"), "{ada_prompt}");
    assert!(ada_prompt.contains("# Architecture"), "{ada_prompt}");
    assert!(
        ada_prompt.contains("Tail invariant: always run scripts/check."),
        "{ada_prompt}"
    );
    assert!(
        ada_prompt.contains("Project memory topics: testing"),
        "{ada_prompt}"
    );
    assert!(
        ada_prompt
            .contains("<memory-of-all-projects>\n- Global preference.\n</memory-of-all-projects>"),
        "{ada_prompt}"
    );
    assert!(
        ada_prompt.contains("<memory>\n- Ada secret preference.\n</memory>"),
        "{ada_prompt}"
    );
    assert!(!ada_prompt.contains('{'), "{ada_prompt}");
    ada_actor.begins();

    // A worker receives bounded read-only `<project-memory>` (60-line worker budget keeping head
    // and tail) while continuing to exclude bot-personal memory.
    ada_actor
        .calls(
            "start_worker",
            json!({ "project": "decoder", "task": "Inspect pipeline" }),
        )
        .unwrap();
    let worker = bench.stage.enter();
    let worker_prompt = &worker.setup.instructions;
    assert!(
        worker_prompt.contains("<project-memory>"),
        "{worker_prompt}"
    );
    assert!(worker_prompt.contains("# Architecture"), "{worker_prompt}");
    assert!(
        worker_prompt.contains("Tail invariant: always run scripts/check."),
        "{worker_prompt}"
    );
    assert!(worker_prompt.contains("lines omitted"), "{worker_prompt}");
    assert!(
        !worker_prompt.contains("Ada secret preference"),
        "{worker_prompt}"
    );
    assert!(
        !worker_prompt.contains("Global preference"),
        "{worker_prompt}"
    );
    assert!(!worker_prompt.contains("<memory>"), "{worker_prompt}");
    assert!(!worker_prompt.contains('{'), "{worker_prompt}");
    worker.begins();

    // Worker can read project memory and project topics via `read_memory`, never bot memory.
    let topic = worker
        .calls(
            "read_memory",
            json!({ "scope": "project", "topic": "testing" }),
        )
        .unwrap();
    assert!(topic.contains("All tests run inside Docker."), "{topic}");
    let refused_bot = worker
        .calls("read_memory", json!({ "scope": "bot" }))
        .unwrap_err();
    assert!(refused_bot.contains("project"), "{refused_bot}");

    // A newly auto-generated specialist bot in the same project inherits `<project-memory>`.
    bench.does(ProjectCommand::Say {
        project,
        words: "@reviewer Check decoder".into(),
    });
    let reviewer = bench.stage.enter();
    assert!(
        reviewer.setup.instructions.contains("<project-memory>"),
        "{}",
        reviewer.setup.instructions
    );
    assert!(
        reviewer
            .setup
            .instructions
            .contains("Tail invariant: always run scripts/check."),
        "{}",
        reviewer.setup.instructions
    );
    assert!(
        !reviewer
            .setup
            .instructions
            .contains("Ada secret preference"),
        "{}",
        reviewer.setup.instructions
    );
}

#[test]
fn remember_and_read_memory_deduplicate_record_acts_and_hint_siblings_without_restart() {
    let bench = Bench::new();
    let project = bench.repository("decoder");
    let ada = bench.bot("Ada");
    let grace = bench.bot("Grace");
    let ada_space = bench.joins(ada, project);
    let grace_space = bench.joins(grace, project);

    let ada_actor = bench.busy_in(ada_space);
    let grace_actor = bench.busy_in(grace_space);
    grace_actor.ends(Outcome::Completed);

    // Ada writes to project shared memory via `remember`.
    let added = ada_actor
        .calls(
            "remember",
            json!({
                "scope": "project",
                "mode": "append",
                "text": "- Run scripts/check in Docker.\n- Prices are in cents.",
            }),
        )
        .unwrap();
    assert!(added.contains("Updated project memory"), "{added}");

    // Appending a whitespace-equivalent duplicate is a clean no-op.
    let dup = ada_actor
        .calls(
            "remember",
            json!({
                "scope": "project",
                "mode": "append",
                "text": "-  Run   scripts/check in Docker.",
            }),
        )
        .unwrap();
    assert!(dup.contains("No changes needed"), "{dup}");

    // Targeted replace and remove work cleanly on project memory.
    ada_actor
        .calls(
            "remember",
            json!({
                "scope": "project",
                "mode": "replace",
                "target": "- Prices are in cents.",
                "text": "- Prices are stored as integer minor units.",
            }),
        )
        .unwrap();
    ada_actor
        .calls(
            "remember",
            json!({
                "scope": "project",
                "mode": "remove",
                "target": "- Run scripts/check in Docker.",
            }),
        )
        .unwrap();

    // Ada also records a bot-scoped topic note.
    ada_actor
        .calls(
            "remember",
            json!({
                "scope": "bot",
                "topic": "style",
                "mode": "append",
                "text": "- Keep diffs minimal.",
            }),
        )
        .unwrap();
    ada_actor.ends(Outcome::Completed);

    let ada_home = bench.now().home(ada_space).unwrap().id;
    let recorded = acts(&bench.reads(ada_home, |entries| acts(entries).len() == 5));
    assert_eq!(
        recorded,
        [
            Act::Noted(BotFile::ProjectMemory),
            Act::LookedAround,
            Act::Noted(BotFile::ProjectMemory),
            Act::Noted(BotFile::ProjectMemory),
            Act::Noted(BotFile::Topic("style".into())),
        ]
    );

    // Grace is NOT restarted by shared memory edits.
    a_while();
    assert!(grace_actor.is_left_alone());

    // On Grace's next turn, she receives a single 1-line freshness hint and can call `read_memory`.
    bench.tell_in(grace_space, "How are prices stored?");
    let grace_prompt = grace_actor.begins();
    assert!(
        grace_prompt.contains("shared memory was updated"),
        "{grace_prompt}"
    );
    let read = grace_actor
        .calls("read_memory", json!({ "scope": "project" }))
        .unwrap();
    assert!(
        read.contains("Prices are stored as integer minor units."),
        "{read}"
    );
    assert!(!read.contains("Run scripts/check"), "{read}");
    grace_actor.ends(Outcome::Completed);

    // No repeated hint when nothing changed since.
    bench.tell_in(grace_space, "Anything else?");
    let second_grace = grace_actor.begins();
    assert!(
        !second_grace.contains("shared memory was updated"),
        "{second_grace}"
    );
    grace_actor.ends(Outcome::Completed);

    // Ada does NOT receive a freshness hint for her own writes.
    bench.tell_in(ada_space, "Check again");
    let ada_next = ada_actor.begins();
    assert!(
        !ada_next.contains("shared memory was updated"),
        "{ada_next}"
    );
    ada_actor.ends(Outcome::Completed);

    // User editing project memory via `BotCommand::Write` triggers freshness hint on next turn
    // without restarting running bots.
    let current = bench
        .engine
        .project_files(project)
        .wait()
        .unwrap()
        .get(&BotFile::ProjectMemory)
        .unwrap()
        .text
        .clone();
    bench.does(BotCommand::Write {
        space: grace_space,
        file: BotFile::ProjectMemory,
        seen: Some(current),
        text: "- User-updated invariant.\n".into(),
    });
    a_while();
    assert!(ada_actor.is_left_alone());
    bench.tell_in(ada_space, "Still up to date?");
    let hinted = ada_actor.begins();
    assert!(hinted.contains("shared memory was updated"), "{hinted}");
}

#[test]
fn project_write_memory_enforces_cas_topic_safety_and_known_project() {
    let bench = Bench::new();
    let missing: ProjectId = Uuid::from_u128(999).into();
    assert_eq!(
        bench.tries(ProjectCommand::WriteMemory {
            project: missing,
            topic: None,
            seen: None,
            text: "x".into(),
        }),
        Err(Refused::Gone)
    );
    assert_eq!(
        bench.engine.project_files(missing).wait(),
        Err(Refused::Gone)
    );

    let project = bench.repository("decoder");
    bench.does(ProjectCommand::WriteMemory {
        project,
        topic: None,
        seen: None,
        text: "v1\n".into(),
    });
    assert_eq!(
        bench.tries(ProjectCommand::WriteMemory {
            project,
            topic: None,
            seen: None,
            text: "v2\n".into(),
        }),
        Err(Refused::Changed)
    );
    bench.does(ProjectCommand::WriteMemory {
        project,
        topic: None,
        seen: Some("v1\n".into()),
        text: "v2\n".into(),
    });
    assert!(matches!(
        bench.tries(ProjectCommand::WriteMemory {
            project,
            topic: Some("../escape".into()),
            seen: None,
            text: "x".into(),
        }),
        Err(Refused::NotWritten(_))
    ));
}
