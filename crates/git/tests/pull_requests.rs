//! Pull requests, with the real `gh` and a server of the tests' own.

mod common;

use common::{
    User,
    github::{Server, checks},
    write,
};
use mia_domain::{Cancel, Checks, CommitId, PullRequest, PullRequestState, Reviewed, Worktree};
use mia_git::{Error, Git, GitHub};
use serde_json::{Value, json};

/// A user whose project is on GitHub, with a worktree that has one commit.
fn begin() -> (User, Server, Worktree, CommitId) {
    let user = User::new();
    let origin = user.folder.join("origin.git");
    let origin = origin.to_str().unwrap();
    user.git(&user.folder, &["init", "--quiet", "--bare", origin]);
    let address = "http://github.localhost/ashes/decoder.git";
    user.git(&user.project, &["remote", "add", "origin", address]);
    user.git(&user.project, &["config", "remote.origin.pushUrl", origin]);
    let worktree = user.worktree();
    write(&worktree.path, "a", "");
    let commit = user.commit_all(&worktree.path, "Work");
    (user, Server::start(), worktree, commit)
}

fn pushed(user: &User) -> Option<CommitId> {
    let origin = user.folder.join("origin.git");
    let (found, commit) = user.try_git(&origin, &["rev-parse", "mia/fix-it-000001"]);
    found.then_some(CommitId(commit))
}

fn github(environment: Vec<(std::ffi::OsString, std::ffi::OsString)>) -> GitHub {
    GitHub::new(Git::new(environment, Cancel::new()))
}

#[test]
fn a_pull_request_is_opened_once_and_then_updated() {
    let (user, server, worktree, commit) = begin();
    let mut environment = server.sign_in(&user);
    // Left over from whatever terminal mia was started in.
    for (name, value) in [
        ("GH_REPO", "someone/else"),
        ("GH_FORCE_TTY", "100%"),
        ("CLICOLOR_FORCE", "1"),
    ] {
        environment.push((name.into(), value.into()));
    }
    let github = github(environment);
    let opened = github
        .open(&worktree, &commit, "--修复超时", "Why:\n\n- `x`")
        .unwrap();
    let expected = PullRequest {
        number: 12,
        url: "http://github.localhost/ashes/decoder/pull/12".into(),
        base: "main".into(),
        state: PullRequestState::Open,
        head: CommitId("0123456789012345678901234567890123456789".into()),
        checks: Checks::None,
        review: Reviewed::NotAsked,
    };
    assert_eq!(opened, expected);
    assert_eq!(pushed(&user).as_ref(), Some(&commit));
    let [created] = &server.created()[..] else {
        panic!("one pull request is created");
    };
    for (field, value) in [
        ("title", "--修复超时"),
        ("body", "Why:\n\n- `x`"),
        ("baseRefName", "main"),
        ("headRefName", "mia/fix-it-000001"),
    ] {
        assert_eq!(created[field], value);
    }

    write(&worktree.path, "b", "");
    let more = user.commit_all(&worktree.path, "More");
    assert_eq!(
        github.open(&worktree, &more, "Title", "Body").unwrap(),
        expected
    );
    assert_eq!(pushed(&user), Some(more));
    assert_eq!(server.created().len(), 1);
}

#[test]
fn a_pull_request_says_how_it_is_doing() {
    let (user, server, worktree, commit) = begin();
    let github = github(server.sign_in(&user));
    let url = github.open(&worktree, &commit, "Title", "").unwrap().url;
    let look = |fields: Value| {
        server.change(fields);
        github.pull_request(&url).unwrap()
    };

    for (fields, state) in [
        (json!({ "isDraft": true }), PullRequestState::Draft),
        (json!({ "state": "CLOSED" }), PullRequestState::Closed),
        (json!({ "state": "MERGED" }), PullRequestState::Merged),
        (
            json!({ "state": "OPEN", "isDraft": false }),
            PullRequestState::Open,
        ),
    ] {
        assert_eq!(look(fields).state, state);
    }

    let someone = json!({ "requestedReviewer": { "__typename": "User", "login": "bai" } });
    for (fields, review) in [
        (
            json!({ "reviewRequests": { "nodes": [someone] } }),
            Reviewed::Wanted,
        ),
        (json!({ "reviewDecision": "APPROVED" }), Reviewed::Approved),
        (
            json!({ "reviewDecision": "CHANGES_REQUESTED" }),
            Reviewed::ChangesRequested,
        ),
        (
            json!({ "reviewDecision": "REVIEW_REQUIRED", "reviewRequests": { "nodes": [] } }),
            Reviewed::Wanted,
        ),
    ] {
        assert_eq!(look(fields).review, review);
    }

    let run = |name: &str, status: &str, conclusion: &str| {
        json!({
            "__typename": "CheckRun", "name": name, "status": status, "conclusion": conclusion,
        })
    };
    let context = |name: &str, state: &str| json!({ "__typename": "StatusContext", "context": name, "state": state });
    let (good, skipped) = (
        run("test", "COMPLETED", "SUCCESS"),
        run("deploy", "COMPLETED", "SKIPPED"),
    );
    for (nodes, expected) in [
        (json!([good, skipped]), Checks::Passing),
        (
            json!([good, context("ci/build", "SUCCESS")]),
            Checks::Passing,
        ),
        (
            json!([good, run("lint", "IN_PROGRESS", "")]),
            Checks::Running,
        ),
        (
            json!([good, context("ci/build", "PENDING")]),
            Checks::Running,
        ),
        (
            json!([
                run("lint", "QUEUED", ""),
                run("格式", "COMPLETED", "TIMED_OUT"),
                good,
                context("ci/build", "FAILURE"),
            ]),
            Checks::Failing(vec!["格式".into(), "ci/build".into()]),
        ),
        // Nobody has heard of these. They are not a success.
        (
            json!([run("new", "COMPLETED", "EXPLODED")]),
            Checks::Failing(vec!["new".into()]),
        ),
        (json!([run("new", "THINKING", "")]), Checks::Running),
    ] {
        let looked = look(json!({ "statusCheckRollup": checks(nodes) }));
        assert_eq!(looked.checks, expected);
    }
}

#[test]
fn nothing_is_pushed_if_no_pull_request_can_follow() {
    let (user, server, worktree, commit) = begin();
    let refuse = |environment| {
        let refused = github(environment)
            .open(&worktree, &commit, "Title", "")
            .unwrap_err();
        assert_eq!(pushed(&user), None);
        refused
    };

    let signed_out = refuse(server.environment(&user));
    assert!(matches!(signed_out, Error::SignedOut), "{signed_out:?}");

    server.break_down();
    let broken = refuse(server.sign_in(&user));
    let said = "`gh pr list` failed: HTTP 502";
    assert!(broken.to_string().starts_with(said), "{broken}");

    #[cfg(unix)]
    {
        use std::{env, os::unix::fs::symlink, path::PathBuf};

        // Only git is installed.
        let programs = user.folder.join("bin");
        std::fs::create_dir(&programs).unwrap();
        let path = env::var_os("PATH").unwrap();
        let git: PathBuf = env::split_paths(&path)
            .map(|folder| folder.join("git"))
            .find(|git| git.exists())
            .unwrap();
        symlink(git, programs.join("git")).unwrap();
        let missing = refuse(vec![
            ("PATH".into(), programs.into()),
            ("HOME".into(), user.folder.clone().into()),
        ]);
        assert!(matches!(missing, Error::NotInstalled("gh")), "{missing:?}");
    }
}
