//! The programs mia runs: they can be canceled, and what is around them does not matter.

mod common;

use std::fs;
#[cfg(unix)]
use std::{
    path::Path,
    thread::{self, sleep},
    time::{Duration, Instant},
};

use common::{User, paths, read, write};
#[cfg(unix)]
use common::{project, session};
use mia_domain::{Cancel, Loss};
use mia_git::{Error, Git};

/// Waits until a script has written its process id, and returns that.
#[cfg(unix)]
fn started(trace: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match fs::read_to_string(trace) {
            Ok(id) if id.ends_with('\n') => return id.trim().into(),
            _ => assert!(Instant::now() < deadline, "the script never started"),
        }
        sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
fn is_running(process: &str) -> bool {
    let stat = fs::read_to_string(format!("/proc/{process}/stat")).unwrap_or_default();
    stat.rsplit_once(')')
        .is_some_and(|(_, rest)| !rest.starts_with(" Z"))
}

#[cfg(unix)]
#[test]
fn a_canceled_worktree_leaves_nothing_behind() {
    let user = User::new();
    write(&user.project, ".gitattributes", "*.md filter=slow\n");
    user.commit_all(&user.project, "Slow files");
    let (filter, trace) = (user.folder.join("filter"), user.folder.join("trace"));
    user.script(
        &filter,
        &format!("echo $$ > {}; exec sleep 600", trace.display()),
    );
    user.configure(&format!(
        "[filter \"slow\"]\nsmudge = {}\n",
        filter.display()
    ));

    let cancel = Cancel::new();
    let git = user.mia_until(&cancel);
    let project = project(&user.project);
    let worktree = git
        .plan(&project, session(1), "Fix it", &user.worktrees)
        .unwrap();
    let process = thread::scope(|scope| {
        let ensured = scope.spawn(|| git.ensure(&worktree));
        let process = started(&trace);
        cancel.cancel();
        let canceled = ensured.join().unwrap().unwrap_err();
        assert!(matches!(canceled, Error::Canceled), "{canceled:?}");
        process
    });
    assert!(!worktree.path.exists());
    assert_eq!(user.git(&user.project, &["branch"]), "* main");
    let deadline = Instant::now() + Duration::from_secs(60);
    while is_running(&process) {
        assert!(Instant::now() < deadline, "the filter still runs");
        sleep(Duration::from_millis(5));
    }

    let canceled = git.checkouts(&worktree.repository).unwrap_err();
    assert!(matches!(canceled, Error::Canceled), "{canceled:?}");
}

#[test]
fn only_a_commit_runs_hooks() {
    let user = User::new();
    let git = user.mia();
    let trace = user.folder.join("trace");
    user.trace_hooks(&trace);
    let silent = || assert!(!trace.exists(), "{}", read(&user.folder, "trace"));

    let worktree = user.worktree();
    write(&worktree.path, "a", "");
    let changes = git.changes(&worktree).unwrap();
    git.standing(&worktree, &changes).unwrap();
    silent();
    let commit = git.commit(&worktree, &changes.snapshot, "Work").unwrap();
    assert!(read(&user.folder, "trace").contains("pre-commit\n"));

    write(&user.project, "b", "");
    user.commit_all(&user.project, "Theirs");
    fs::remove_file(&trace).unwrap();
    git.merge(&worktree, &commit, "Merge").unwrap();
    git.remove(&worktree, &Loss::default()).unwrap();
    silent();
}

#[cfg(unix)]
#[test]
fn a_program_a_hook_leaves_behind_holds_nobody_up() {
    let user = User::new();
    let worktree = user.worktree();
    let trace = user.folder.join("trace");
    let script = format!("sleep 600 &\necho $! > {}", trace.display());
    user.script(&user.project.join(".git/hooks/post-commit"), &script);
    write(&worktree.path, "a", "");
    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    git.commit(&worktree, &changes.snapshot, "Work").unwrap();
    let process = started(&trace);
    assert!(is_running(&process));
    let killed = std::process::Command::new("kill").arg(process).status();
    assert!(killed.unwrap().success());
}

#[test]
fn what_mia_was_started_with_does_not_lead_git_astray() {
    let user = User::new();
    let worktree = user.worktree();
    write(&worktree.path, "a", "");
    let mut environment = user.environment();
    for (name, value) in [
        ("GIT_DIR", "/nowhere"),
        ("GIT_WORK_TREE", "/nowhere"),
        ("GIT_INDEX_FILE", "/nowhere"),
        ("GIT_OBJECT_DIRECTORY", "/nowhere"),
        ("GIT_CONFIG_COUNT", "many"),
        ("GIT_EXTERNAL_DIFF", "false"),
        ("GIT_DIFF_OPTS", "--unified=0"),
        ("GIT_LITERAL_PATHSPECS", "1"),
        ("GIT_TRACE", "1"),
        ("GIT_AUTHOR_NAME", "白"),
    ] {
        environment.push((name.into(), value.into()));
    }
    let git = Git::new(environment, Cancel::new());
    let repository = git.repository(&user.project).unwrap();
    assert_eq!(repository.path, worktree.repository);
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.uncommitted, paths(["a"]));
    git.commit(&worktree, &changes.snapshot, "Work").unwrap();
    let author = user.git(&worktree.path, &["log", "-1", "--format=%an"]);
    assert_eq!(author, "白");
}

#[test]
fn a_missing_or_old_git_is_named() {
    let user = User::new();
    let programs = user.folder.join("bin");
    let environment = [("PATH".into(), programs.clone().into())];
    let git = Git::new(environment, Cancel::new());
    let missing = git.repository(&user.project).unwrap_err();
    assert!(matches!(missing, Error::NotInstalled("git")), "{missing:?}");

    user.script(&programs.join("git"), "echo git version 2.34.1");
    let old = git.repository(&user.project).unwrap_err();
    assert!(
        matches!(&old, Error::TooOld(version) if version == "2.34.1"),
        "{old:?}"
    );
}
