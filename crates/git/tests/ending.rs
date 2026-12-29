//! A worktree goes away only with the user's word for everything that goes with it.

mod common;

use std::fs;

use common::{User, paths, read, write};
use mia_domain::{Commit, Loss, Worktree};
use mia_git::{Error, Git};

fn subjects(loss: &Loss) -> Vec<&str> {
    loss.commits.iter().map(|commit| &*commit.subject).collect()
}

#[track_caller]
fn assert_refused(git: &Git, worktree: &Worktree, accepted: &Loss) {
    let refused = git.remove(worktree, accepted).unwrap_err();
    assert!(matches!(refused, Error::Changed), "{refused:?}");
}

#[track_caller]
fn assert_gone(user: &User, worktree: &Worktree) {
    assert!(!worktree.path.exists());
    assert_eq!(user.git(&user.project, &["branch"]), "* main");
    assert_eq!(user.mia().checkouts(&worktree.repository).unwrap().len(), 1);
}

#[test]
fn a_worktree_with_nothing_to_lose_can_just_be_removed() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    assert!(git.loss(&worktree).unwrap().is_empty());
    git.remove(&worktree, &Loss::default()).unwrap();
    assert_gone(&user, &worktree);

    // Merged work is in the target.
    git.ensure(&worktree).unwrap();
    write(&worktree.path, "new.rs", "new\n");
    let commit = user.commit_all(&worktree.path, "Work");
    git.merge(&worktree, &commit, "Merge").unwrap();
    git.remove(&worktree, &Loss::default()).unwrap();
    assert_gone(&user, &worktree);
    assert_eq!(read(&user.project, "new.rs"), "new\n");
}

#[test]
fn everything_that_would_be_lost_is_named_before() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let path = &worktree.path;
    write(path, ".gitignore", "target/\n*.log\n");
    user.commit_all(path, "Ignore 日志");
    write(path, "src/main.rs", "fn main() { run() }\n");
    let last = user.commit_all(path, "Run\n\nMore about it.");
    write(path, "README.md", "edited\n");
    write(path, "new/notes.txt", "");
    write(path, "target/debug/a", "");
    write(path, "x.log", "");
    user.git(path, &["init", "--quiet", "clone"]);

    let loss = git.loss(&worktree).unwrap();
    assert!(!loss.is_empty());
    assert_eq!(loss.files, paths(["README.md", "new/notes.txt"]));
    assert_eq!(loss.ignored, paths(["target", "x.log"]));
    assert_eq!(loss.repositories, paths(["clone"]));
    assert_eq!(subjects(&loss), ["Run", "Ignore 日志"]);
    assert_eq!(
        loss.commits[0],
        Commit {
            id: last,
            subject: "Run".into()
        }
    );

    assert_refused(&git, &worktree, &Loss::default());
    assert_eq!(read(path, "README.md"), "edited\n");
    git.remove(&worktree, &loss).unwrap();
    assert_gone(&user, &worktree);
}

#[test]
fn an_agreement_covers_only_what_was_named() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    write(&worktree.path, "a", "one\n");
    let loss = git.loss(&worktree).unwrap();

    write(&worktree.path, "a", "two\n");
    assert_refused(&git, &worktree, &loss);
    write(&worktree.path, "a", "one\n");
    user.git(&worktree.path, &["init", "--quiet", "b"]);
    assert_refused(&git, &worktree, &loss);
    fs::remove_dir_all(worktree.path.join("b")).unwrap();
    user.git(
        &worktree.path,
        &["commit", "--quiet", "--allow-empty", "-m", "c"],
    );
    assert_refused(&git, &worktree, &loss);

    let loss = git.loss(&worktree).unwrap();
    // Logs and build results may come and go.
    write(&user.project, ".git/info/exclude", "*.log\n");
    write(&worktree.path, "x.log", "");
    git.remove(&worktree, &loss).unwrap();
    assert_gone(&user, &worktree);
}

#[test]
fn commits_that_are_kept_elsewhere_are_not_lost() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    let remote = user.folder.join("origin.git");
    let remote = remote.to_str().unwrap();
    user.git(&user.folder, &["init", "--quiet", "--bare", remote]);
    user.git(&user.project, &["remote", "add", "origin", remote]);
    write(&worktree.path, "a", "");
    let commit = user.commit_all(&worktree.path, "Pushed");
    git.push(&worktree, &commit).unwrap();
    assert!(git.loss(&worktree).unwrap().is_empty());

    write(&worktree.path, "b", "");
    user.commit_all(&worktree.path, "Tagged");
    user.git(&worktree.path, &["tag", "v1"]);
    user.git(&worktree.path, &["checkout", "--quiet", "-b", "agent"]);
    write(&worktree.path, "c", "");
    user.commit_all(&worktree.path, "On a branch of the agent's");
    user.git(&worktree.path, &["checkout", "--quiet", "--detach"]);
    write(&worktree.path, "d", "");
    user.commit_all(&worktree.path, "On no branch");
    assert_eq!(subjects(&git.loss(&worktree).unwrap()), ["On no branch"]);
}

#[test]
fn a_worktree_whose_folder_is_gone_can_be_removed() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    write(&worktree.path, "a", "");
    user.commit_all(&worktree.path, "Work");
    fs::remove_dir_all(&worktree.path).unwrap();
    let loss = git.loss(&worktree).unwrap();
    assert_eq!(subjects(&loss), ["Work"]);
    git.remove(&worktree, &loss).unwrap();
    assert_gone(&user, &worktree);
    // As often as anyone likes.
    git.remove(&worktree, &Loss::default()).unwrap();
}

#[cfg(unix)]
#[test]
fn links_out_of_the_worktree_lose_nothing() {
    use std::os::unix::fs::symlink;

    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    write(&user.folder, "own/file", "the user's\n");
    symlink(user.folder.join("own"), worktree.path.join("link")).unwrap();
    let loss = git.loss(&worktree).unwrap();
    assert_eq!(loss.files, paths(["link"]));
    git.remove(&worktree, &loss).unwrap();
    assert_gone(&user, &worktree);
    assert_eq!(read(&user.folder, "own/file"), "the user's\n");
}

#[test]
fn a_repository_the_agent_began_in_place_of_the_worktree_is_named() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    fs::remove_file(worktree.path.join(".git")).unwrap();
    user.git(&worktree.path, &["init", "--quiet"]);
    write(&worktree.path, "a", "");
    user.commit_all(&worktree.path, "In another repository");

    let loss = git.loss(&worktree).unwrap();
    assert_eq!(loss.files, paths(["a"]));
    assert_eq!(loss.repositories, paths(["."]));
    git.remove(&worktree, &loss).unwrap();
    assert_gone(&user, &worktree);
}

#[test]
fn what_a_submodule_holds_is_named() {
    let user = User::new();
    user.git(&user.folder, &["init", "--quiet", "library"]);
    let library = user.folder.join("library");
    write(&library, "lib.rs", "");
    user.commit_all(&library, "Begin");
    let source = library.to_str().unwrap();
    user.configure("[protocol \"file\"]\nallow = always\n");
    user.git(
        &user.project,
        &["submodule", "--quiet", "add", source, "库"],
    );
    user.commit_all(&user.project, "Use the library");

    let git = user.mia();
    let worktree = user.worktree();
    assert!(git.loss(&worktree).unwrap().is_empty());
    user.git(
        &worktree.path,
        &["submodule", "--quiet", "update", "--init"],
    );
    let loss = git.loss(&worktree).unwrap();
    assert_eq!(loss.repositories, paths(["库"]));
    git.remove(&worktree, &loss).unwrap();
    assert_gone(&user, &worktree);
}

#[test]
fn a_branch_the_user_has_checked_out_stays() {
    let user = User::new();
    let git = user.mia();
    let worktree = user.worktree();
    write(&worktree.path, "a", "");
    let commit = user.commit_all(&worktree.path, "Work");
    user.git(&worktree.path, &["checkout", "--quiet", "--detach"]);
    user.git(&user.project, &["checkout", "--quiet", &worktree.branch]);

    assert!(git.loss(&worktree).unwrap().is_empty());
    git.remove(&worktree, &Loss::default()).unwrap();
    assert!(!worktree.path.exists());
    assert_eq!(user.commit(&user.project, "HEAD"), commit);
}
