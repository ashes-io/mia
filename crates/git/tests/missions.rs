//! The work of several members comes together on the branch of their mission, while nobody watches
//! and nothing of the user's is touched.

mod common;

use std::{fs, path::PathBuf};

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

/// Joins all that is in the worktree of a member.
fn join(user: &User, member: &Worktree) -> Result<CommitId, Error> {
    let git = user.mia().unattended();
    let seen = git.changes(member)?.snapshot.clone();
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
fn what_keeps_work_from_being_joined_is_told_apart_and_mended() {
    let user = User::new();
    let mission = mission(&user);
    let worktree = member(&user, &mission, 1, "Codec");
    write(&worktree.path, "codec.rs", "");
    let refused = || {
        let error = join(&user, &worktree).unwrap_err();
        user.mia().cause(&worktree, error)
    };
    let project = project(&user.project);

    user.configure("[user]\nname =\nemail =\nuseConfigOnly = true\n");
    assert!(matches!(refused(), Error::NoAuthor));
    let unknown = user.mia().require_author(&project);
    assert!(matches!(unknown, Err(Error::NoAuthor)));
    user.configure("[user]\nname = 青\nemail = qing@example.com\n");
    user.mia().require_author(&project).unwrap();

    let repository = &worktree.repository;
    let lock = repository.join(format!("refs/heads/{}.lock", mission.branch));
    fs::write(&lock, "").unwrap();
    let error = refused();
    assert!(
        matches!(&error, Error::Locked(file) if *file == lock),
        "{error:?}"
    );
    fs::remove_file(lock).unwrap();

    // What is left in the worktree's own folder comes from whoever works there.
    write(&worktree.path, "more.rs", "");
    let name = worktree.path.file_name().unwrap();
    let lock = repository.join("worktrees").join(name).join("index.lock");
    fs::write(&lock, "").unwrap();
    let error = refused();
    assert!(
        matches!(&error, Error::Unfit(said) if said.contains("index.lock")),
        "{error:?}"
    );
    fs::remove_file(lock).unwrap();

    let elsewhere = user.folder.join("elsewhere");
    fs::rename(repository, &elsewhere).unwrap();
    let error = refused();
    assert!(matches!(error, Error::NotARepository), "{error:?}");
    fs::rename(elsewhere, repository).unwrap();

    join(&user, &worktree).unwrap();
    let all = ["README.md", "codec.rs", "more.rs", "src/main.rs"];
    assert_eq!(files(&user, &mission.branch), all);
}

#[test]
fn git_that_can_do_nothing_does_not_lack_an_author() {
    let user = User::new();
    user.configure("[user\n");
    let refused = user.mia().require_author(&project(&user.project));
    assert!(matches!(refused, Err(Error::Failed { .. })), "{refused:?}");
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

#[test]
fn a_judge_gets_the_work_as_one_commit_on_top_of_all_that_is_joined() {
    let user = User::new();
    let mission = mission(&user);
    let [first, second, judge] =
        [(1, "Codec"), (2, "Tests"), (3, "Review")].map(|(n, job)| member(&user, &mission, n, job));
    write(&second.path, "tests/codec.rs", "// draft\n");
    user.commit_all(&second.path, "Draft");
    write(&second.path, "tests/codec.rs", "// tests\n");
    let work = user.commit_all(&second.path, "Tests");
    write(&first.path, "src/codec.rs", "// codec\n");
    let joined = join(&user, &first).unwrap();

    let git = user.mia().unattended();
    let shown = git
        .show(&judge, &second, &work, "Tests for the codec")
        .unwrap();
    assert_eq!(user.commit(&judge.path, "HEAD"), shown);
    assert_eq!(user.commit(&judge.path, "HEAD~1"), joined);
    let changed = user.git(&judge.path, &["show", "--format=%s", "--name-only"]);
    assert_eq!(changed, "Tests for the codec\n\ntests/codec.rs");
    assert_eq!(read(&judge.path, "tests/codec.rs"), "// tests\n");
    assert_eq!(read(&judge.path, "src/codec.rs"), "// codec\n");

    // Work that is joined already, or changes nothing, does not look like that of somebody else.
    join(&user, &second).unwrap();
    git.show(&judge, &second, &work, "Once more").unwrap();
    let changed = user.git(&judge.path, &["show", "--format=%s", "--name-only"]);
    assert_eq!(changed, "Once more");
    assert_eq!(
        user.commit(&user.project, &mission.branch),
        user.commit(&judge.path, "HEAD~1")
    );
}

#[test]
fn what_a_judge_has_done_is_gone_before_the_next_work_and_moves_no_branch() {
    let user = User::new();
    write(&user.project, ".gitignore", "target\n");
    user.commit_all(&user.project, "Ignore what is built");
    user.git(&user.project, &["branch", "theirs"]);
    let mission = mission(&user);
    let (builder, judge) = (
        member(&user, &mission, 1, "Codec"),
        member(&user, &mission, 2, "Review"),
    );
    write(&builder.path, "a", "");
    let work = user.commit_all(&builder.path, "A");

    user.git(&judge.path, &["switch", "--quiet", "theirs"]);
    write(&judge.path, "README.md", "# Mine\n");
    user.git(&judge.path, &["add", "--all"]);
    write(&judge.path, "README.md", "# Mine again\n");
    write(&judge.path, "notes/today.md", "");
    user.git(&judge.path, &["init", "--quiet", "clone"]);
    write(&judge.path, "target/codec", "built");
    let theirs = user.commit(&user.project, "theirs");

    let git = user.mia().unattended();
    git.show(&judge, &builder, &work, "A").unwrap();
    let status = user.git(&judge.path, &["status", "--porcelain", "--branch"]);
    assert_eq!(status, format!("## {}", judge.branch));
    assert_eq!(read(&judge.path, "README.md"), "# Decoder\n");
    assert!(!judge.path.join("notes").exists() && !judge.path.join("clone").exists());
    assert_eq!(read(&judge.path, "target/codec"), "built");
    assert_eq!(user.commit(&user.project, "theirs"), theirs);
    assert_eq!(user.commit(&user.project, &mission.branch), mission.start);
}

#[test]
fn work_that_conflicts_with_what_is_joined_comes_before_no_judge() {
    let user = User::new();
    let mission = mission(&user);
    let [first, second, judge] =
        [(1, "Title"), (2, "Name"), (3, "Review")].map(|(n, job)| member(&user, &mission, n, job));
    write(&first.path, "README.md", "# Fast decoder\n");
    join(&user, &first).unwrap();
    write(&second.path, "README.md", "# Decoder 2\n");
    let work = user.commit_all(&second.path, "Name");
    write(&judge.path, "notes.md", "");

    let git = user.mia().unattended();
    let refused = git.show(&judge, &second, &work, "Name").unwrap_err();
    let is_expected = matches!(&refused, Error::Conflicts(files) if *files == paths(["README.md"]));
    assert!(is_expected, "{refused:?}");
    assert!(judge.path.join("notes.md").exists());
    assert_eq!(user.commit(&judge.path, "HEAD"), judge.start);
}
