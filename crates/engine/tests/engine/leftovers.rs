//! Worktrees of which no session is left.

use std::{fs, path::Path, sync::Arc};

use mia_domain::*;

use crate::{bench::*, landing::git};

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
