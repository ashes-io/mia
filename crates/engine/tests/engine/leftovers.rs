//! Worktrees of which no session is left.

use std::{fs, path::Path, sync::Arc};

use mia_domain::*;
use serde_json::json;

use crate::{bench::*, landing::git, script};

#[test]
fn what_a_deleted_worker_has_not_committed_stays_until_the_user_has_seen_it_all() {
    let bench = Bench::new();
    let (_ada, worker) = bench.bot_with_worker("Fix the parser");
    let folder = worker.setup.folder.path().to_owned();
    fs::write(folder.join("parser.rs"), "fn parse() {}").unwrap();
    bench.does(SessionCommand::Delete(bench.worker("Fix the parser")));
    worker.leaves();
    let (project, seen) = leftover(&bench, "parser.rs");
    assert_eq!(seen.worktree.path, folder);

    fs::write(folder.join("lexer.rs"), "fn lex() {}").unwrap();
    let clear = |leftover| bench.tries(ProjectCommand::Clear { project, leftover });
    let mut other = Leftover::clone(&seen);
    other.worktree.path = folder.with_file_name("of-nobody");
    assert_eq!(clear(other.into()), Err(Refused::Gone));
    assert_eq!(clear(seen), Ok(()));
    let (_, seen) = leftover(&bench, "lexer.rs");
    assert!(folder.join("parser.rs").exists());
    assert_eq!(clear(seen.clone()), Ok(()));
    wait_until(|| !folder.exists());
    let known = bench.folder.path().join("decoder");
    wait_until(|| git(&known, &["branch"]) == "* main");
    assert_eq!(clear(seen), Err(Refused::Gone));
}

#[test]
fn what_nobody_needs_goes_at_the_start_and_the_rest_is_shown() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    let own = worker.setup.folder.path().to_owned();
    let known = bench.folder.path().join("decoder");
    let old = |name: &str| {
        let path = own.with_file_name(name);
        let (branch, folder) = (format!("mia/{name}"), path.to_str().unwrap());
        git(&known, &["worktree", "add", "-q", "-b", &branch, folder]);
        path
    };
    let (empty, full) = (old("one-000001"), old("two-000002"));
    fs::write(full.join("notes.txt"), "Do not lose this.").unwrap();
    drop((ada, worker));
    let bench = bench.restart();
    let (_, seen) = leftover(&bench, "notes.txt");
    assert_eq!(seen.worktree.path, full);
    assert!(!empty.exists() && own.exists());
    let branches = git(&known, &["branch"]);
    assert!(!branches.contains("one-000001"), "{branches}");
}

#[test]
fn nobody_looks_into_a_project_that_is_not_trusted() {
    let bench = Bench::new();
    let (_ada, worker) = bench.bot_with_worker("Fix the parser");
    let folder = worker.setup.folder.path().to_owned();
    fs::write(folder.join("parser.rs"), "fn parse() {}").unwrap();
    let project = bench.now().projects[0].id;
    let trust = |trusted| bench.does(ProjectCommand::Trust { project, trusted });
    trust(false);
    worker.leaves();
    bench.does(SessionCommand::Delete(bench.worker("Fix the parser")));
    a_while();
    assert!(bench.now().projects[0].leftovers.is_empty());
    trust(true);
    leftover(&bench, "parser.rs");
    trust(false);
    assert!(bench.now().projects[0].leftovers.is_empty());
}

/// Waits until this file is among what is left in the first project, which is one worktree.
#[track_caller]
fn leftover(bench: &Bench, file: &str) -> (ProjectId, Arc<Leftover>) {
    let has = |leftovers: &[Arc<Leftover>]| {
        let mut files = leftovers.iter().flat_map(|it| &it.loss.files);
        files.any(|it| it == Path::new(file))
    };
    let workbench = bench.sees(|it| has(&it.projects[0].leftovers));
    let Project { id, leftovers, .. } = &workbench.projects[0];
    assert_eq!(leftovers.len(), 1);
    (*id, leftovers[0].clone())
}

#[test]
fn deleting_a_bot_while_a_members_worktree_is_held_keeps_unmerged_work_and_clears_empty_ones() {
    let bench = Bench::new();
    let probe = bench.folder.path().join("slow-judge");
    let stage = bench.folder.path().display();
    script::write(
        &probe,
        &format!(
            r#"touch "{stage}/probing"; until [ -e "{stage}/probed" ]; do sleep 0.01; done; exit 1"#
        ),
    );
    let slow_id = AgentId("slow-judge".into());
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!(AgentSettings {
            custom: vec![CustomAgent {
                id: slow_id.clone(),
                name: "Slow".into(),
                program: probe.to_string_lossy().into_owned(),
                arguments: Vec::new(),
                mode: Mode::Chat,
            }],
            ..AgentSettings::default()
        }),
    });
    let team_id = new_id();
    let slow_choice = AgentChoice {
        agent: slow_id,
        selection: Selection {
            model: Some("m".into()),
            options: Default::default(),
        },
    };
    bench.does(Command::Set {
        name: TeamSettings::NAME.into(),
        value: json!(TeamSettings {
            usual: Some(team_id),
            teams: vec![Team {
                id: team_id,
                name: "Slow review".into(),
                rows: vec![TeamRow {
                    duty: Duty::Review,
                    entries: vec![Who::Agent(slow_choice).into()],
                    elsewhere: true,
                }],
            }],
            ..TeamSettings::default()
        }),
    });

    // 1. A member whose worktree has a commit that is not on any other branch yet, and whose
    // program has already ended while its worktree is held to prepare a judge.
    let led = bench.led();
    let bot = bench.now().bots[0].id;
    led.home
        .calls(
            "add_part",
            json!({"title": "Codec", "done_means": "Works.", "judges": ["review"]}),
        )
        .unwrap();
    led.adds("Codec", "build", Some(2)).unwrap();
    let (builder, work_folder) = bench.next_member();
    fs::write(work_folder.join("codec.rs"), "pub fn decode() {}\n").unwrap();
    builder.finishes(true);

    wait_until(|| bench.folder.path().join("probing").exists());
    bench.does(BotCommand::Delete(bot));
    led.home.leaves();
    fs::write(bench.folder.path().join("probed"), "").unwrap();

    let workbench = bench.sees(|it| !it.projects[0].leftovers.is_empty());
    let project = workbench.projects[0].id;
    let found = workbench.projects[0].leftovers[0].clone();
    assert_eq!(found.worktree.path, work_folder);
    assert_eq!(found.loss.commits.len(), 1);
    bench.does(ProjectCommand::Clear {
        project,
        leftover: found,
    });
    wait_until(|| !work_folder.exists());

    // 2. An empty worktree held in the same way is cleared away once released, leaving no leftover.
    let _ = fs::remove_file(bench.folder.path().join("probing"));
    let _ = fs::remove_file(bench.folder.path().join("probed"));
    let space = bench.joins(bench.bot("Grace"), project);
    let home = bench.busy_in(space);
    let grace = bench
        .now()
        .bots
        .iter()
        .find(|b| b.name == "Grace")
        .unwrap()
        .id;
    home.calls(
        "create_item",
        json!({"title": "Goal", "done_means": "Done."}),
    )
    .unwrap();
    home.calls("begin_mission", json!({"item": 3})).unwrap();
    let home = bench.renewed(home);
    home.begins();
    home.calls(
        "add_part",
        json!({"title": "Idle", "done_means": "Nothing.", "judges": ["review"]}),
    )
    .unwrap();
    home.calls(
        "add_member",
        json!({"name": "Idle", "duty": "build", "task": "Inspect", "item": 4}),
    )
    .unwrap();
    let (idle, idle_folder) = bench.next_member();
    idle.finishes(true);

    wait_until(|| bench.folder.path().join("probing").exists());
    bench.does(BotCommand::Delete(grace));
    home.leaves();
    fs::write(bench.folder.path().join("probed"), "").unwrap();

    wait_until(|| !idle_folder.exists());
    assert!(bench.now().projects[0].leftovers.is_empty());
}

#[test]
fn clearing_a_leftover_cancels_cleanly_when_mia_ends() {
    let bench = Bench::new();
    let (ada, worker) = bench.bot_with_worker("Fix the parser");
    let folder = worker.setup.folder.path().to_owned();
    let worker_id = bench.worker("Fix the parser");
    let bot = bench.now().bots[0].id;
    fs::write(folder.join("parser.rs"), "fn parse() {}\n").unwrap();
    bench.does(BotCommand::Pause { bot, paused: true });
    ada.leaves();
    worker.leaves();
    bench.does(SessionCommand::Delete(worker_id));
    let (project, seen) = leftover(&bench, "parser.rs");

    let known = bench.folder.path().join("decoder");
    let filter = bench.folder.path().join("pause-clean");
    let stage = bench.folder.path().display();
    script::write(
        &filter,
        &format!("touch \"{stage}/tidying\"; sleep 60; exec cat"),
    );
    fs::create_dir_all(known.join(".git/info")).unwrap();
    fs::write(
        known.join(".git/info/attributes"),
        "parser.rs filter=pause\n",
    )
    .unwrap();
    git(
        &known,
        &["config", "filter.pause.clean", filter.to_str().unwrap()],
    );

    bench.does(ProjectCommand::Clear {
        project,
        leftover: seen,
    });
    wait_until(|| bench.folder.path().join("tidying").exists());
    assert!(bench.engine.quit(std::time::Duration::from_secs(5)));
    assert!(folder.join("parser.rs").exists());
}
