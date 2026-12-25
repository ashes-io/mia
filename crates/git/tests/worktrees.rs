//! A worker gets a folder and a branch of its own.

mod common;

use std::fs;

use common::{User, project, read, session, write};
use mia_domain::{CommitId, TrustedFolder, Worktree};
use mia_git::{Checkout, Error};

#[test]
fn a_worker_gets_a_folder_and_a_branch_named_after_its_job() {
    let user = User::new();
    let git = user.mia();
    for (job, name) in [
        ("Fix the login: time-out!", "fix-the-login-time-out-00abcd"),
        ("修复登录超时", "修复登录超时-00abcd"),
        ("--force ../../x", "force-x-00abcd"),
        ("🎉", "job-00abcd"),
        (
            "Rewrite the whole parser so that it copes with nested comments",
            "rewrite-the-whole-parser-so-that-it-cope-00abcd",
        ),
    ] {
        let decoder = project(&user.project);
        let planned = git.plan(&decoder, session(0xabcd), job, &user.worktrees);
        let worktree = planned.unwrap();
        assert_eq!(worktree.branch, format!("mia/{name}"));
        assert_eq!(worktree.path, user.worktrees.join("decoder").join(name));
        assert_eq!(worktree.folder.as_os_str(), worktree.path.as_os_str());
        assert_eq!(worktree.start, user.commit(&user.project, "main"));
        assert_eq!(worktree.target.as_deref(), Some("main"));
        assert!(!worktree.path.exists());

        git.ensure(&worktree).unwrap();
        assert_eq!(read(&worktree.path, "src/main.rs"), "fn main() {}\n");
        let branch = user.git(&worktree.path, &["symbolic-ref", "HEAD"]);
        assert_eq!(branch, format!("refs/heads/mia/{name}"));
        assert_eq!(user.commit(&worktree.path, "HEAD"), worktree.start);
        assert!(git.changes(&worktree).unwrap().files.is_empty());
    }
}

#[test]
fn what_the_user_has_not_committed_is_counted_and_left_out() {
    let user = User::new();
    assert_eq!(user.worktree().left_out, 0);
    write(&user.project, ".gitignore", "*.log\n");
    write(&user.project, "x.log", "");
    write(&user.project, "new/file", "");
    fs::remove_file(user.project.join("README.md")).unwrap();
    let project = project(&user.project);
    let git = user.mia();
    let worktree = git.plan(&project, session(2), "Go on", &user.worktrees);
    assert_eq!(worktree.unwrap().left_out, 3);
}

#[test]
fn the_worktrees_of_a_project_are_found_whoever_they_were_for() {
    for has_own_mia in [false, true] {
        let user = User::new();
        let git = user.mia();
        let decoder = project(&user.project);
        let find = || {
            let mut found = git.worktrees(&decoder, &user.worktrees).unwrap();
            found.sort_by(|a, b| a.path.cmp(&b.path));
            found
        };
        assert!(find().is_empty());
        if has_own_mia {
            user.git(&user.project, &["branch", "mia"]);
        }
        let first = user.worktree();
        // The agent has gone to a branch of its own.
        user.git(&first.path, &["switch", "--quiet", "--create", "other"]);
        let second = git.plan(&decoder, session(2), "Write it", &user.worktrees);
        let second = second.unwrap();
        git.ensure(&second).unwrap();
        fs::remove_dir_all(&second.path).unwrap();
        user.git(&user.project, &["worktree", "add", "--quiet", "../own"]);

        let known = |it: Worktree| (it.repository, it.path, it.branch);
        let found: Vec<_> = find().into_iter().map(known).collect();
        assert_eq!(found, [first, second].map(known));
    }
}

#[test]
fn names_never_collide() {
    let user = User::new();
    let git = user.mia();
    let plan = || {
        let decoder = project(&user.project);
        git.plan(&decoder, session(1), "Fix it", &user.worktrees)
            .unwrap()
    };
    assert_eq!(plan().branch, "mia/fix-it-000001");

    user.git(&user.project, &["branch", "mia/fix-it-000001"]);
    let whole = "fix-it-01926d3c000070008000000000000001";
    assert_eq!(plan().branch, format!("mia/{whole}"));
    user.git(&user.project, &["branch", "-D", "mia/fix-it-000001"]);

    fs::create_dir_all(user.worktrees.join("decoder/fix-it-000001")).unwrap();
    assert_eq!(plan().path, user.worktrees.join("decoder").join(whole));

    user.git(&user.project, &["branch", "mia"]);
    let worktree = plan();
    assert_eq!(worktree.branch, format!("mia-{whole}"));
    git.ensure(&worktree).unwrap();
}

#[test]
fn what_the_user_has_not_committed_stays_where_it_is() {
    let user = User::new();
    write(&user.project, "README.md", "# Staged\n");
    user.git(&user.project, &["add", "README.md"]);
    write(&user.project, "README.md", "# Edited\n");
    write(&user.project, "notes.txt", "mine\n");
    let before = user.git(&user.project, &["status", "--porcelain"]);

    let worktree = user.worktree();
    assert_eq!(read(&worktree.path, "README.md"), "# Decoder\n");
    assert!(!worktree.path.join("notes.txt").exists());
    assert_eq!(read(&user.project, "README.md"), "# Edited\n");
    let after = user.git(&user.project, &["status", "--porcelain"]);
    assert_eq!(before, "MM README.md\n?? notes.txt");
    assert_eq!(after, before);
}

#[test]
fn a_project_can_be_a_folder_inside_a_repository() {
    let user = User::new();
    let git = user.mia();
    write(&user.project, "apps/网站/index.html", "");
    let folder = project(&user.project.join("apps/网站"));

    // Its files are not committed yet, so the folder will not be there.
    let plan = || git.plan(&folder, session(1), "Fix it", &user.worktrees);
    let worktree = plan().unwrap();
    assert_eq!(worktree.folder, worktree.path);

    user.commit_all(&user.project, "Add the site");
    let worktree = plan().unwrap();
    assert_eq!(worktree.path, user.worktrees.join("网站/fix-it-000001"));
    assert_eq!(worktree.folder, worktree.path.join("apps/网站"));
    git.ensure(&worktree).unwrap();
    assert!(worktree.folder.join("index.html").exists());
}

#[test]
fn a_project_can_be_a_worktree_itself_or_a_repository_without_files() {
    let user = User::new();
    let git = user.mia();
    user.git(
        &user.project,
        &["worktree", "add", "--quiet", "-b", "feature", "../feature"],
    );
    user.git(
        &user.folder,
        &["clone", "--quiet", "--bare", "decoder", "bare"],
    );
    for (folder, repository, target) in [
        ("feature", "decoder/.git", "feature"),
        ("bare", "bare", "main"),
    ] {
        let project = project(&user.folder.join(folder));
        let planned = git.plan(&project, session(1), folder, &user.worktrees);
        let worktree = planned.unwrap();
        assert_eq!(worktree.repository, user.folder.join(repository));
        assert_eq!(worktree.target.as_deref(), Some(target));
        git.ensure(&worktree).unwrap();
        assert_eq!(read(&worktree.path, "README.md"), "# Decoder\n");
    }
}

#[test]
fn work_that_starts_from_no_branch_has_no_target() {
    let user = User::new();
    user.git(&user.project, &["checkout", "--quiet", "--detach"]);
    let worktree = user.worktree();
    assert_eq!(worktree.target, None);
    assert_eq!(worktree.start, user.commit(&user.project, "main"));
}

#[test]
fn some_folders_cannot_have_worktrees() {
    let user = User::without_project();
    let git = user.mia();
    let plan = |project: &TrustedFolder| {
        git.plan(project, session(1), "Fix it", &user.worktrees)
            .unwrap_err()
    };
    let missing = plan(&project(&user.project));
    assert!(matches!(missing, Error::NoFolder(folder) if folder == user.project));

    fs::create_dir(&user.project).unwrap();
    let plain = plan(&project(&user.project));
    assert!(matches!(plain, Error::NotARepository), "{plain:?}");

    user.git(&user.project, &["init", "--quiet"]);
    let empty = plan(&project(&user.project));
    assert!(matches!(empty, Error::NoCommits), "{empty:?}");
}

#[test]
fn a_folder_deleted_by_hand_comes_back_with_what_was_committed() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    write(&worktree.path, "src/main.rs", "fn main() { run() }\n");
    let commit = user.commit_all(&worktree.path, "Run");
    write(&worktree.path, "README.md", "not committed");

    // As long as everything is there, nothing is touched.
    git.ensure(&worktree).unwrap();
    assert_eq!(read(&worktree.path, "README.md"), "not committed");

    fs::remove_dir_all(&worktree.path).unwrap();
    git.ensure(&worktree).unwrap();
    assert_eq!(user.commit(&worktree.path, "HEAD"), commit);
    assert_eq!(read(&worktree.path, "src/main.rs"), "fn main() { run() }\n");
    assert_eq!(read(&worktree.path, "README.md"), "# Decoder\n");
}

#[test]
fn all_checkouts_of_a_repository_are_listed() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let (old, held) = (user.folder.join("旧 的"), user.folder.join("held"));
    for (folder, more) in [(&old, None), (&held, Some("--lock"))] {
        let folder = folder.to_str().unwrap();
        let args = ["worktree", "add", "--quiet", "--detach", folder];
        let args: Vec<_> = args.into_iter().chain(more).collect();
        user.git(&user.project, &args);
        fs::remove_dir_all(folder).unwrap();
    }

    let mut checkouts = git.checkouts(&worktree.repository).unwrap();
    checkouts.sort_by(|a, b| a.path.cmp(&b.path));
    let checkout = |path: &std::path::Path, branch: Option<&str>, gone| Checkout {
        path: path.into(),
        branch: branch.map(Into::into),
        gone,
    };
    assert_eq!(
        checkouts,
        [
            checkout(&user.project, Some("main"), false),
            checkout(&held, None, false),
            checkout(&worktree.path, Some("mia/fix-it-000001"), false),
            checkout(&old, None, true),
        ]
    );
}

#[test]
fn a_worktree_that_cannot_be_made_leaves_nothing_behind() {
    let user = User::new();
    let git = user.mia();
    let decoder = project(&user.project);
    let mut worktree = git
        .plan(&decoder, session(1), "Fix it", &user.worktrees)
        .unwrap();
    worktree.start = CommitId("0123456789012345678901234567890123456789".into());
    let failed = git.ensure(&worktree).unwrap_err();
    assert!(
        matches!(&failed, Error::Failed { command, said } if command == "git worktree add" && !said.is_empty()),
        "{failed:?}"
    );
    assert!(!worktree.path.exists());
    assert_eq!(user.git(&user.project, &["branch"]), "* main");
    assert_eq!(git.checkouts(&worktree.repository).unwrap().len(), 1);
}
