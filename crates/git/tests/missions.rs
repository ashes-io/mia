//! The work of several members comes together on the branch of their mission, while nobody watches
//! and nothing of the user's is touched.

mod common;

use std::path::PathBuf;

use common::{User, paths, project, read, session, write};
use mia_domain::{CommitId, MissionId, Standing, Worktree};
use mia_git::Error;
use uuid::Uuid;

/// The branch of a new mission.
fn mission(user: &User) -> Worktree {
    let id = MissionId::from(Uuid::from_u128(0x0192_6d3c_0000_7000_8000_0000_0000_beef));
    let git = user.mia();
    let mission = git
        .plan(
            &project(&user.project),
            id,
            "Faster decoder",
            &user.worktrees,
        )
        .unwrap();
    git.ensure_branch(&mission).unwrap();
    mission
}

fn member(user: &User, mission: &Worktree, n: u128, job: &str) -> Worktree {
    let git = user.mia();
    let worktree = git.plan_member(mission, session(n), job).unwrap();
    git.ensure(&worktree).unwrap();
    worktree
}

#[test]
fn nobody_can_commit_before_git_knows_the_user() {
    let user = User::new();
    let check = || user.mia().require_author(&project(&user.project));
    check().unwrap();
    write(
        &user.folder,
        ".gitconfig",
        "[user]\nuseConfigOnly = true\nname = 青\n",
    );
    assert!(matches!(check(), Err(Error::NoAuthor)));
    user.git(&user.project, &["config", "user.email", "qing@example.com"]);
    check().unwrap();
}

/// Joins all that is in the worktree of a member.
fn join(user: &User, member: &Worktree) -> Result<CommitId, Error> {
    let git = user.mia().unattended();
    let seen = git.changes(member).unwrap().snapshot.clone();
    git.commit_and_merge(member, &seen, "Work of a member")
}

fn files(user: &User, commit: &str) -> Vec<String> {
    let files = user.git(
        &user.project,
        &["ls-tree", "-r", "--name-only", commit, "--"],
    );
    files.lines().map(Into::into).collect()
}

#[test]
fn work_that_is_joined_is_where_the_next_member_begins() {
    let user = User::new();
    write(&user.project, "README.md", "# Not committed\n");
    let mission = mission(&user);
    assert_eq!(mission.branch, "mia/faster-decoder-00beef");
    assert_eq!(mission.target.as_deref(), Some("main"));
    assert_eq!(user.commit(&user.project, &mission.branch), mission.start);
    assert!(!mission.path.exists());

    let first = member(&user, &mission, 1, "Codec");
    let second = member(&user, &mission, 2, "Tests");
    assert_eq!(first.target.as_deref(), Some(&*mission.branch));
    assert_eq!(first.path, user.worktrees.join("decoder/codec-000001"));
    write(&first.path, "src/codec.rs", "// codec\n");
    write(&second.path, "tests/codec.rs", "// tests\n");
    user.commit_all(&second.path, "Tests");
    // What the user does meanwhile has nothing to do with the mission.
    write(&user.project, "notes.md", "");

    join(&user, &first).unwrap();
    let last = join(&user, &second).unwrap();
    let all = ["README.md", "src/codec.rs", "src/main.rs", "tests/codec.rs"];
    assert_eq!(files(&user, &mission.branch), all);
    assert_eq!(user.commit(&user.project, &mission.branch), last);
    assert_eq!(join(&user, &second).unwrap(), last);

    let third = member(&user, &mission, 3, "Codec");
    assert_eq!(third.start, last);
    assert_eq!(read(&third.path, "src/codec.rs"), "// codec\n");

    assert_eq!(user.commit(&user.project, "main"), mission.start);
    let status = user.git(&user.project, &["status", "--porcelain"]);
    assert_eq!(status, " M README.md\n?? notes.md");
}

#[test]
fn two_members_that_change_the_same_line_are_joined_once_the_second_has_solved_it() {
    let user = User::new();
    let mission = mission(&user);
    let (first, second) = (
        member(&user, &mission, 1, "Title"),
        member(&user, &mission, 2, "Name"),
    );
    write(&first.path, "README.md", "# Fast decoder\n");
    write(&second.path, "README.md", "# Decoder 2\n");
    write(&second.path, "new.md", "");
    let joined = join(&user, &first).unwrap();

    let refused = join(&user, &second).unwrap_err();
    let is_expected = matches!(&refused, Error::Conflicts(files) if *files == paths(["README.md"]));
    assert!(is_expected, "{refused:?}");
    assert_eq!(user.commit(&user.project, &mission.branch), joined);
    assert_eq!(user.commit(&second.path, "HEAD"), second.start);

    // It does that where it works.
    user.commit_all(&second.path, "Name");
    let (merged, _) = user.try_git(&second.path, &["merge", &mission.branch]);
    assert!(!merged);
    write(&second.path, "README.md", "# Fast decoder 2\n");
    user.commit_all(&second.path, "Merge the mission");
    join(&user, &second).unwrap();
    let text = user.git(
        &user.project,
        &["show", &format!("{}:README.md", mission.branch)],
    );
    assert_eq!(text, "# Fast decoder 2");
}

#[test]
fn what_has_changed_since_it_was_seen_is_not_joined() {
    let user = User::new();
    let mission = mission(&user);
    let worktree = member(&user, &mission, 1, "Codec");
    write(&worktree.path, "a", "seen\n");
    let git = user.mia().unattended();
    let seen = git.changes(&worktree).unwrap().snapshot.clone();
    write(&worktree.path, "a", "not seen\n");
    let refused = git.commit_and_merge(&worktree, &seen, "Work").unwrap_err();
    assert!(matches!(refused, Error::Changed), "{refused:?}");
    assert_eq!(user.commit(&user.project, &mission.branch), mission.start);
}

#[test]
fn nothing_of_the_users_runs_and_nothing_is_signed_without_them() {
    let user = User::new();
    let trace = user.folder.join("trace");
    let mission = mission(&user);
    let (first, second) = (
        member(&user, &mission, 1, "A"),
        member(&user, &mission, 2, "B"),
    );
    write(&first.path, "a", "");
    write(&second.path, "b", "");
    user.commit_all(&second.path, "B");
    user.trace_hooks(&trace);
    let program = user.folder.join("sign");
    user.script(&program, &format!("echo sign >> {}", trace.display()));
    user.configure(&format!(
        "[commit]\ngpgSign = true\n[gpg]\nprogram = {}\n",
        program.display()
    ));

    join(&user, &first).unwrap();
    join(&user, &second).unwrap();
    assert_eq!(files(&user, &mission.branch).len(), 4);
    assert!(!trace.exists(), "{}", read(&user.folder, "trace"));
}

#[test]
fn the_user_lands_all_of_it_as_one_change_also_if_the_target_has_moved_on() {
    let user = User::new();
    let mission = mission(&user);
    for (n, name) in [(1, "a"), (2, "b")] {
        let worktree = member(&user, &mission, n, name);
        write(&worktree.path, name, "");
        join(&user, &worktree).unwrap();
    }
    write(&user.project, "theirs", "");
    user.commit_all(&user.project, "Theirs");

    let git = user.mia();
    git.ensure(&mission).unwrap();
    let look = git.changes(&mission).unwrap();
    let changed: Vec<PathBuf> = look.files.iter().map(|file| file.path.clone()).collect();
    assert_eq!(changed, paths(["a", "b"]));
    let standing = git.standing(&mission, &look).unwrap();
    let target_has_moved = true;
    assert_eq!(standing, Standing::Clean { target_has_moved });
    git.commit_and_merge(&mission, &look.snapshot, "Faster decoder")
        .unwrap();
    let all = ["README.md", "a", "b", "src/main.rs", "theirs"];
    assert_eq!(files(&user, "main"), all);
}

#[test]
fn a_member_works_in_the_folder_of_the_project() {
    let user = User::new();
    write(&user.project, "apps/site/index.html", "");
    user.commit_all(&user.project, "Site");
    let git = user.mia();
    let site = project(&user.project.join("apps/site"));
    let mission = git
        .plan(&site, session(9), "Site", &user.worktrees)
        .unwrap();
    git.ensure_branch(&mission).unwrap();
    let worktree = member(&user, &mission, 1, "Style");
    assert_eq!(worktree.folder, worktree.path.join("apps/site"));
    assert!(worktree.folder.join("index.html").exists());

    user.git(&user.project, &["branch", "-D", &mission.branch]);
    let refused = git.plan_member(&mission, session(2), "Style").unwrap_err();
    assert!(matches!(refused, Error::NoTarget), "{refused:?}");
}

#[test]
fn a_branch_that_is_there_stays_as_it_is() {
    let user = User::new();
    let mission = mission(&user);
    let worktree = member(&user, &mission, 1, "A");
    write(&worktree.path, "a", "");
    let joined = join(&user, &worktree).unwrap();
    user.mia().ensure_branch(&mission).unwrap();
    assert_eq!(user.commit(&user.project, &mission.branch), joined);
}
