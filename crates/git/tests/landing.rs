//! Work is committed, merged and pushed, and nothing of the user's is lost on the way.

mod common;

use std::{fs, path::Path};

use common::{User, paths, read, write};
use mia_domain::{CommitId, Standing, Worktree};
use mia_git::Error;

/// The message of a commit and its files, each with a letter for its kind of change.
fn show(user: &User, folder: &Path, commit: &str) -> String {
    let format = "--format=%an <%ae>%n%B";
    user.git(folder, &["show", "--name-status", format, commit])
}

/// Changes a file in the worktree and commits that as the agent would.
fn work(user: &User, worktree: &Worktree, name: &str, content: &str) -> CommitId {
    write(&worktree.path, name, content);
    user.commit_all(&worktree.path, "Work")
}

const CLEAN: Standing = Standing::Clean {
    target_has_moved: false,
};
const APART: Standing = Standing::Clean {
    target_has_moved: true,
};

fn standing(user: &User, worktree: &Worktree) -> Standing {
    let git = user.mia();
    let look = git.changes(worktree).unwrap();
    git.standing(worktree, &look).unwrap()
}

fn status(user: &User) -> String {
    user.git(&user.project, &["status", "--porcelain", "--branch"])
}

#[test]
fn a_commit_holds_exactly_what_was_seen() {
    let user = User::new();
    let worktree = user.worktree();
    write(&worktree.path, "src/解码.rs", "// new\n");
    fs::remove_file(worktree.path.join("README.md")).unwrap();
    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    let message = "修复超时\n\n#42 is a heading here, not a comment.";
    let commit = git.commit(&worktree, &changes.snapshot, message).unwrap();
    assert_eq!(user.commit(&worktree.path, "mia/fix-it-000001"), commit);
    assert_eq!(
        show(&user, &worktree.path, "HEAD"),
        format!(
            "青 <qing@example.com>\n{message}\n\n\nD\tREADME.md\nA\t\"src/\\350\\247\\243\\347\\240\\201.rs\""
        )
    );
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.uncommitted, paths([]));
    assert_eq!(changes.files.len(), 2);

    // The user's own folder is on another branch and stays as it is.
    assert_eq!(status(&user), "## main");
}

#[test]
fn what_nobody_has_seen_is_not_committed() {
    let user = User::new();
    let worktree = user.worktree();
    let git = user.mia();
    write(&worktree.path, "a", "seen\n");
    let changes = git.changes(&worktree).unwrap();
    let refuse = || {
        let refused = git
            .commit(&worktree, &changes.snapshot, "Work")
            .unwrap_err();
        assert!(matches!(refused, Error::Changed), "{refused:?}");
    };
    write(&worktree.path, "a", "not seen\n");
    refuse();
    write(&worktree.path, "a", "seen\n");
    write(&worktree.path, "b", "not seen\n");
    refuse();
    assert_eq!(user.commit(&worktree.path, "HEAD"), worktree.start);

    fs::remove_file(worktree.path.join("b")).unwrap();
    git.commit(&worktree, &changes.snapshot, "Work").unwrap();
    refuse();

    // A merge checks whether everything was seen before it looks for conflicts or stages anything.
    let changes = git.changes(&worktree).unwrap();
    write(&user.project, "README.md", "theirs\n");
    user.commit_all(&user.project, "Theirs");
    write(&worktree.path, "README.md", "not seen\n");
    let refused = git
        .commit_and_merge(&worktree, &changes.snapshot, "Work")
        .unwrap_err();
    assert!(matches!(refused, Error::Changed), "{refused:?}");
    assert_eq!(
        user.git(&worktree.path, &["status", "--porcelain"]),
        " M README.md"
    );
}

#[test]
fn the_users_hooks_have_their_say_about_a_commit() {
    let user = User::new();
    let worktree = user.worktree();
    let git = user.mia();
    write(&worktree.path, "a", "TODO\n");
    let changes = git.changes(&worktree).unwrap();
    let hooks = user.project.join(".git/hooks");
    user.script(
        &hooks.join("pre-commit"),
        "if git grep --cached TODO; then echo 还有没做完的事 >&2; exit 1; fi",
    );
    user.script(&hooks.join("commit-msg"), "echo 'Reviewed: yes' >> $1");
    let refused = git
        .commit(&worktree, &changes.snapshot, "Work")
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "`git commit` failed: a:TODO\n还有没做完的事"
    );
    assert_eq!(user.commit(&worktree.path, "HEAD"), worktree.start);

    write(&worktree.path, "a", "done\n");
    let changes = git.changes(&worktree).unwrap();
    git.commit(&worktree, &changes.snapshot, "Work").unwrap();
    let message = user.git(&worktree.path, &["log", "-1", "--format=%B"]);
    assert_eq!(message, "Work\nReviewed: yes");
}

#[test]
fn a_merge_the_agent_left_unfinished_is_not_committed() {
    let user = User::new();
    let worktree = user.worktree();
    work(&user, &worktree, "README.md", "theirs\n");
    write(&user.project, "README.md", "ours\n");
    user.commit_all(&user.project, "Ours");
    let (merged, _) = user.try_git(&worktree.path, &["merge", "main"]);
    assert!(!merged);

    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    assert_eq!(changes.uncommitted, paths(["README.md"]));
    let refused = git
        .commit(&worktree, &changes.snapshot, "Merge")
        .unwrap_err();
    assert!(
        matches!(&refused, Error::Conflicts(files) if *files == paths(["README.md"])),
        "{refused:?}"
    );

    write(&worktree.path, "README.md", "both\n");
    user.git(&worktree.path, &["add", "README.md"]);
    let changes = git.changes(&worktree).unwrap();
    git.commit(&worktree, &changes.snapshot, "Merge").unwrap();
    let parents = user.git(&worktree.path, &["log", "-1", "--format=%p"]);
    assert_eq!(parents.split(' ').count(), 2);
}

#[test]
fn commits_and_merges_are_signed_if_the_user_wants_that() {
    let user = User::new();
    let worktree = user.worktree();
    let program = user.folder.join("sign");
    user.script(
        &program,
        "cat > /dev/null; echo '[GNUPG:] SIG_CREATED ' >&2; echo SIGNED",
    );
    let program = program.display();
    user.configure(&format!(
        "[commit]\ngpgSign = true\n[gpg]\nprogram = {program}\n"
    ));
    write(&worktree.path, "a", "");
    let git = user.mia();
    let changes = git.changes(&worktree).unwrap();
    let commit = git.commit(&worktree, &changes.snapshot, "Work").unwrap();
    write(&user.project, "b", "");
    user.commit_all(&user.project, "Theirs");
    git.merge(&worktree, &commit, "Merge").unwrap();
    for name in ["mia/fix-it-000001", "main"] {
        let commit = user.git(&user.project, &["cat-file", "commit", name]);
        assert!(commit.contains("gpgsig SIGNED"), "{commit}");
    }
}

#[test]
fn work_is_merged_into_the_branch_it_came_from() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    assert_eq!(standing(&user, &worktree), Standing::Nothing);
    let commit = work(&user, &worktree, "new.rs", "new\n");
    assert_eq!(standing(&user, &worktree), CLEAN);

    assert_eq!(git.merge(&worktree, &commit, "Merge").unwrap(), commit);
    assert_eq!(user.commit(&user.project, "main"), commit);
    assert_eq!(read(&user.project, "new.rs"), "new\n");
    assert_eq!(status(&user), "## main");
    assert_eq!(standing(&user, &worktree), Standing::Contained);
    // Once more changes nothing.
    assert_eq!(git.merge(&worktree, &commit, "Merge").unwrap(), commit);
}

#[test]
fn a_target_that_has_moved_on_keeps_what_it_has() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let ours = work(&user, &worktree, "ours.rs", "ours\n");
    write(&user.project, "theirs.rs", "theirs\n");
    let theirs = user.commit_all(&user.project, "Theirs");

    assert_eq!(standing(&user, &worktree), APART);
    let merged = git.merge(&worktree, &ours, "合并登录修复\n").unwrap();
    assert_eq!(user.commit(&user.project, "main"), merged);
    let log = user.git(&user.project, &["log", "-1", "--format=%an %H %P %B"]);
    assert_eq!(log, format!("青 {merged} {theirs} {ours} 合并登录修复"));
    assert_eq!(read(&user.project, "ours.rs"), "ours\n");
    assert_eq!(read(&user.project, "theirs.rs"), "theirs\n");
    assert_eq!(status(&user), "## main");
}

#[test]
fn a_target_that_is_not_checked_out_is_merged_into_as_well() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let commit = work(&user, &worktree, "new.rs", "new\n");
    user.git(&user.project, &["checkout", "--quiet", "-b", "other"]);
    write(&user.project, "README.md", "not committed\n");

    // It was checked out in a folder that no longer exists.
    let gone = user.folder.join("gone");
    let gone_name = gone.to_str().unwrap();
    user.git(
        &user.project,
        &["worktree", "add", "--quiet", gone_name, "main"],
    );
    fs::remove_dir_all(&gone).unwrap();

    assert_eq!(git.merge(&worktree, &commit, "Merge").unwrap(), commit);
    assert_eq!(user.commit(&user.project, "main"), commit);
    assert_eq!(status(&user), "## other\n M README.md");
}

#[test]
fn a_conflict_is_reported_and_leaves_no_trace() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    write(&worktree.path, "说明.md", "ours\n");
    write(&worktree.path, "fine", "");
    fs::remove_file(worktree.path.join("src/main.rs")).unwrap();
    let ours = work(&user, &worktree, "README.md", "ours\n");
    write(&user.project, "说明.md", "theirs\n");
    write(&user.project, "src/main.rs", "fn main() { theirs() }\n");
    write(&user.project, "README.md", "theirs\n");
    let theirs = user.commit_all(&user.project, "Theirs");

    let files = paths(["README.md", "src/main.rs", "说明.md"]);
    assert_eq!(
        standing(&user, &worktree),
        Standing::Conflicts(files.clone())
    );
    let refused = git.merge(&worktree, &ours, "Merge").unwrap_err();
    assert!(
        matches!(&refused, Error::Conflicts(found) if *found == files),
        "{refused:?}"
    );
    assert_eq!(user.commit(&user.project, "main"), theirs);
    assert_eq!(status(&user), "## main");
    assert_eq!(read(&user.project, "README.md"), "theirs\n");
    assert!(!user.project.join(".git/MERGE_HEAD").exists());
}

#[test]
fn what_the_user_has_not_committed_survives_a_merge() {
    let user = User::new();
    user.configure("[merge]\nautoStash = true\nff = false\n");
    write(&user.project, ".gitignore", ".env\n");
    user.commit_all(&user.project, "Ignore");
    let git = user.mia();
    let worktree = user.worktree();
    write(&worktree.path, "new/file", "ours\n");
    write(&worktree.path, ".env", "ours\n");
    user.git(&worktree.path, &["add", "--force", ".env"]);
    let commit = work(&user, &worktree, "README.md", "ours\n");

    // An edited file, a new one where a folder is to be, and an ignored one.
    for (name, content) in [
        ("README.md", "mine\n"),
        ("new", "mine\n"),
        (".env", "mine\n"),
    ] {
        let old = fs::read(user.project.join(name)).ok();
        write(&user.project, name, content);
        write(&user.project, "src/main.rs", "fn main() { mine() }\n");
        let before = status(&user);
        let refused = git.merge(&worktree, &commit, "Merge").unwrap_err();
        assert!(
            matches!(&refused, Error::InTheWay { folder, files }
                if *folder == user.project && *files == paths([name])),
            "{refused:?}"
        );
        assert_eq!(status(&user), before);
        assert_eq!(read(&user.project, name), "mine\n");
        assert_eq!(user.commit(&user.project, "main"), worktree.start);
        match old {
            Some(old) => write(&user.project, name, old),
            None => fs::remove_file(user.project.join(name)).unwrap(),
        }
    }

    // Changes that are not in the way stay as they are.
    assert_eq!(git.merge(&worktree, &commit, "Merge").unwrap(), commit);
    assert_eq!(status(&user), "## main\n M src/main.rs");
    assert_eq!(read(&user.project, "src/main.rs"), "fn main() { mine() }\n");
    assert_eq!(read(&user.project, "README.md"), "ours\n");
}

#[test]
fn work_that_is_not_committed_stands_as_if_it_were() {
    let user = User::new();
    let worktree = user.worktree();
    write(&worktree.path, "README.md", "ours\n");
    assert_eq!(standing(&user, &worktree), CLEAN);
    write(&user.project, "README.md", "theirs\n");
    user.commit_all(&user.project, "Theirs");
    let objects = || user.git(&user.project, &["count-objects"]);
    let before = objects();
    let conflicts = Standing::Conflicts(paths(["README.md"]));
    assert_eq!(standing(&user, &worktree), conflicts);
    assert_eq!(objects(), before);
    write(&worktree.path, "README.md", "theirs\n");
    assert_eq!(standing(&user, &worktree), Standing::Contained);
}

#[test]
fn only_the_commit_that_was_named_is_merged_and_pushed() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let origin = add_remote(&user, "origin");
    let seen = work(&user, &worktree, "a", "");
    work(&user, &worktree, "b", "");
    git.push(&worktree, &seen).unwrap();
    let pushed = user.git(&origin, &["rev-parse", "mia/fix-it-000001"]);
    assert_eq!(pushed, seen.0);
    assert_eq!(git.merge(&worktree, &seen, "Merge").unwrap(), seen);
    assert_eq!(user.commit(&user.project, "main"), seen);
}

#[test]
fn work_without_a_target_cannot_be_merged() {
    let user = User::new();
    let git = user.mia();
    user.git(&user.project, &["checkout", "--quiet", "-b", "short-lived"]);
    let worktree = user.worktree();
    let commit = work(&user, &worktree, "a", "");
    user.git(&user.project, &["checkout", "--quiet", "main"]);
    user.git(&user.project, &["branch", "-D", "short-lived"]);
    for worktree in [
        &worktree,
        &Worktree {
            target: None,
            ..worktree.clone()
        },
    ] {
        let refused = git.merge(worktree, &commit, "Merge").unwrap_err();
        assert!(matches!(refused, Error::NoTarget), "{refused:?}");
        assert_eq!(standing(&user, worktree), Standing::NoTarget);
    }
}

#[test]
fn a_squash_merge_is_recognised_as_far_as_that_is_certain() {
    let user = User::new();
    let worktree = user.worktree();
    work(&user, &worktree, "new.rs", "one\n");
    work(&user, &worktree, "new.rs", "one\ntwo\n");
    user.git(&user.project, &["merge", "--squash", "mia/fix-it-000001"]);
    user.commit_all(&user.project, "Squashed");
    assert_eq!(standing(&user, &worktree), Standing::Contained);

    write(&user.project, "README.md", "something else\n");
    user.commit_all(&user.project, "Go on");
    assert_eq!(standing(&user, &worktree), Standing::Contained);

    // Whether the target replaced the work or never had it cannot be known.
    write(&user.project, "new.rs", "one\nthree\n");
    user.commit_all(&user.project, "Change it");
    assert_eq!(
        standing(&user, &worktree),
        Standing::Conflicts(paths(["new.rs"]))
    );
}

/// Gives the project a remote and returns the remote's folder.
fn add_remote(user: &User, name: &str) -> std::path::PathBuf {
    let folder = user.folder.join(name).with_extension("git");
    let path = folder.to_str().unwrap();
    user.git(&user.folder, &["init", "--quiet", "--bare", path]);
    user.git(&user.project, &["remote", "add", name, path]);
    folder
}

#[test]
fn work_is_pushed_to_where_its_target_is_pushed() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let commit = work(&user, &worktree, "a", "");
    let refused = git.push(&worktree, &commit).unwrap_err();
    assert!(matches!(refused, Error::NoRemote), "{refused:?}");

    let arrived = |remote: &Path| user.try_git(remote, &["rev-parse", "mia/fix-it-000001"]);
    let only = add_remote(&user, "somewhere");
    assert_eq!(git.push(&worktree, &commit).unwrap(), "mia/fix-it-000001");
    assert_eq!(arrived(&only), (true, commit.0.clone()));

    let other = add_remote(&user, "elsewhere");
    let refused = git.push(&worktree, &commit).unwrap_err();
    assert!(matches!(refused, Error::NoRemote), "{refused:?}");

    let origin = add_remote(&user, "origin");
    git.push(&worktree, &commit).unwrap();
    assert!(arrived(&origin).0);
    assert!(!arrived(&other).0);

    user.git(
        &user.project,
        &["config", "remote.pushDefault", "elsewhere"],
    );
    git.push(&worktree, &commit).unwrap();
    assert!(arrived(&other).0);
}

#[test]
fn pushing_overwrites_nothing_and_asks_the_users_hook() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let origin = add_remote(&user, "origin");
    let commit = work(&user, &worktree, "a", "");
    git.push(&worktree, &commit).unwrap();
    let pushed = user.git(&origin, &["rev-parse", "mia/fix-it-000001"]);

    user.git(
        &worktree.path,
        &["commit", "--quiet", "--amend", "-m", "Rewritten"],
    );
    let commit = user.commit(&worktree.path, "HEAD");
    let refused = git.push(&worktree, &commit).unwrap_err();
    assert!(matches!(refused, Error::Failed { .. }), "{refused:?}");
    assert_eq!(
        user.git(&origin, &["rev-parse", "mia/fix-it-000001"]),
        pushed
    );

    let hook = user.project.join(".git/hooks/pre-push");
    user.script(&hook, "echo 今天不行 >&2; exit 1");
    user.git(&worktree.path, &["checkout", "--quiet", "-b", "another"]);
    let refused = git.push(&worktree, &commit).unwrap_err().to_string();
    assert!(refused.contains("今天不行"), "{refused}");

    user.git(&worktree.path, &["checkout", "--quiet", "--detach"]);
    let refused = git.push(&worktree, &commit).unwrap_err();
    assert!(matches!(refused, Error::NoBranch), "{refused:?}");
}
