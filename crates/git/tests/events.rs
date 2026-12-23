//! What has happened on GitHub, with the real `gh` and a server of the tests' own.

mod common;

use std::ffi::OsString;

use common::{
    User,
    github::{Answer, Server},
};
use jiff::Timestamp;
use mia_domain::{Cancel, Detail, EventKind, GitHubEvent};
use mia_git::{Error, Git, GitHub, News};
use serde_json::{Value, json};

/// When GitHub answers.
const NOW: &str = "2026-12-23T19:00:00Z";
const DATE: &str = "Date: Wed, 23 Dec 2026 19:00:00 GMT\r\n";

/// A user whose project is a fork on GitHub.
fn begin() -> (User, Server) {
    let user = User::new();
    for (remote, owner) in [("origin", "qing"), ("upstream", "ashes")] {
        let address = format!("http://github.localhost/{owner}/decoder.git");
        user.git(&user.project, &["remote", "add", remote, &address]);
    }
    (user, Server::start())
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// Asks for everything since six in the evening.
fn look(
    user: &User,
    environment: Vec<(OsString, OsString)>,
    kinds: &[EventKind],
) -> Result<News, Error> {
    let github = GitHub::new(Git::new(environment, Cancel::new()));
    let kinds = kinds.iter().copied().collect();
    let project = common::project(&user.project);
    github.events(&project, &kinds, at("2026-12-23T18:00:00Z"))
}

fn happened(repository: Value) -> Answer {
    Answer {
        status: "200 OK",
        headers: DATE.into(),
        body: json!({ "data": { "viewer": { "login": "qing" }, "repository": repository } }),
    }
}

/// An issue as GitHub describes it, opened before anyone looked.
fn issue(number: u64, title: &str) -> Value {
    json!({
        "id": format!("I_{number}"),
        "number": number,
        "title": title,
        "url": format!("http://github.localhost/ashes/decoder/issues/{number}"),
        "body": "It is slow.",
        "createdAt": "2026-12-01T08:00:00Z",
        "author": { "login": "octocat" },
        "authorAssociation": "NONE",
        "labels": { "nodes": [{ "name": "bug" }, { "name": "mia" }] },
        "timelineItems": { "nodes": [] },
    })
}

fn pull_request(number: u64, title: &str) -> Value {
    let mut pull_request = issue(number, title);
    let more = json!({
        "id": format!("PR_{number}"),
        "url": format!("http://github.localhost/ashes/decoder/pull/{number}"),
        "isDraft": false,
        "state": "OPEN",
        "closedAt": null,
        "mergedBy": null,
        "headRefOid": "0123456789012345678901234567890123456789",
        "statusCheckRollup": null,
    });
    let fields = pull_request.as_object_mut().unwrap();
    fields.extend(more.as_object().unwrap().clone());
    pull_request
}

fn with(mut value: Value, fields: Value) -> Value {
    let object = value.as_object_mut().unwrap();
    object.extend(fields.as_object().unwrap().clone());
    value
}

/// All that has happened, a line for each: what, where, who and how it ended.
fn lines(news: &News) -> Vec<String> {
    let line = |it: &GitHubEvent| {
        let by = it.by.as_deref().unwrap_or("-");
        let detail = it.detail.as_ref().map(Detail::words).unwrap_or_default();
        format!("{:?} #{} {by} {detail}", it.kind, it.number)
    };
    news.events.iter().map(line).collect()
}

#[test]
fn everything_about_pull_requests_is_told_with_who_did_it() {
    let (user, server) = begin();
    let environment = server.sign_in(&user);
    let talk = json!({ "timelineItems": { "nodes": [
        {
            "__typename": "IssueComment",
            "id": "IC_1",
            "url": "http://github.localhost/ashes/decoder/pull/7#issuecomment-1",
            "body": "Does it pass \"make test\"?\n",
            "createdAt": "2026-12-23T18:10:00Z",
            "author": { "login": "mallory" },
            "authorAssociation": "NONE",
        },
        {
            "__typename": "PullRequestReview",
            "id": "PRR_1",
            "url": "http://github.localhost/ashes/decoder/pull/7#pullrequestreview-1",
            "body": "",
            "submittedAt": "2026-12-23T18:20:00Z",
            "author": { "login": "qing" },
            "authorAssociation": "OWNER",
            "state": "CHANGES_REQUESTED",
        },
        // An unfinished review, which only its author can see.
        {
            "__typename": "PullRequestReview",
            "id": "PRR_2",
            "url": "http://github.localhost/ashes/decoder/pull/7#pullrequestreview-2",
            "body": "",
            "submittedAt": null,
            "author": { "login": "qing" },
            "authorAssociation": "OWNER",
            "state": "PENDING",
        },
    ] } });
    server.answer_with(happened(json!({ "pullRequests": { "nodes": [
        with(pull_request(7, "Decode faster"), talk),
        with(pull_request(8, "Try it"), json!({
            "createdAt": "2026-12-23T18:30:00Z", "isDraft": true, "author": null,
        })),
        with(pull_request(9, "Fix it"), json!({
            "state": "MERGED", "closedAt": "2026-12-23T18:40:00Z", "mergedBy": { "login": "qing" },
        })),
        with(pull_request(10, "Drop it"), json!({
            "state": "CLOSED", "closedAt": "2026-12-23T18:50:00Z",
        })),
        with(pull_request(11, "Old"), json!({
            "state": "MERGED", "closedAt": "2026-12-23T17:59:59Z", "mergedBy": { "login": "qing" },
        })),
    ] } })));

    let news = look(&user, environment, &EventKind::ALL).unwrap();
    assert_eq!(news.at, at(NOW));
    assert_eq!(
        lines(&news),
        [
            "PullRequestCommented #7 mallory ",
            "PullRequestReviewed #7 qing changes requested",
            "PullRequestOpened #8 - draft",
            "PullRequestClosed #9 qing merged",
            "PullRequestClosed #10 - not merged",
        ]
    );
    let expected = GitHubEvent {
        id: "IC_1".into(),
        at: at("2026-12-23T18:10:00Z"),
        kind: EventKind::PullRequestCommented,
        number: 7,
        title: "Decode faster".into(),
        url: "http://github.localhost/ashes/decoder/pull/7#issuecomment-1".into(),
        labels: vec!["bug".into(), "mia".into()],
        by: Some("mallory".into()),
        standing: Some("NONE".into()),
        by_user: false,
        detail: None,
        text: "Does it pass \"make test\"?".into(),
    };
    assert_eq!(news.events[0], expected);
    let own: Vec<_> = news.events.iter().map(|event| event.by_user).collect();
    assert_eq!(own, [false, true, false, true, false]);
    let opened = &news.events[2];
    assert_eq!(
        (&*opened.text, opened.standing.as_deref()),
        ("It is slow.", Some("NONE"))
    );
    let [wanted] = &server.wanted()[..] else {
        panic!("it is asked once");
    };
    let expected = json!({
        "owner": "ashes", "name": "decoder", "since": "2026-12-23T18:00:00Z",
        "pulls": true, "issues": true,
    });
    assert_eq!(*wanted, expected);
}

#[test]
fn everything_about_issues_is_told_and_an_assignment_only_to_the_user() {
    let (user, server) = begin();
    let environment = server.sign_in(&user);
    let changes = json!({ "timelineItems": { "nodes": [
        {
            "__typename": "LabeledEvent",
            "id": "LE_1",
            "createdAt": "2026-12-23T18:10:00Z",
            "actor": { "login": "qing" },
            "label": { "name": "mia" },
        },
        {
            "__typename": "AssignedEvent",
            "id": "AE_1",
            "createdAt": "2026-12-23T18:20:00Z",
            "actor": { "login": "octocat" },
            "assignee": { "login": "octocat" },
        },
        // GitHub names only users, and not the bots or teams it could be.
        {
            "__typename": "AssignedEvent",
            "id": "AE_2",
            "createdAt": "2026-12-23T18:20:00Z",
            "actor": { "login": "octocat" },
            "assignee": {},
        },
        {
            "__typename": "AssignedEvent",
            "id": "AE_3",
            "createdAt": "2026-12-23T18:30:00Z",
            "actor": { "login": "octocat" },
            "assignee": { "login": "qing" },
        },
        {
            "__typename": "IssueComment",
            "id": "IC_1",
            "url": "http://github.localhost/ashes/decoder/issues/5#issuecomment-1",
            "body": "解".repeat(5000),
            "createdAt": "2026-12-23T18:40:00Z",
            "author": { "login": "octocat" },
            "authorAssociation": "CONTRIBUTOR",
        },
    ] } });
    let new = json!({ "createdAt": "2026-12-23T18:50:00Z" });
    server.answer_with(happened(json!({ "issues": { "nodes": [
        with(issue(5, "Slow"), changes),
        with(issue(6, "Wrong"), new),
    ] } })));

    let kinds = [
        EventKind::IssueOpened,
        EventKind::IssueCommented,
        EventKind::IssueLabeled,
        EventKind::IssueAssigned,
    ];
    let news = look(&user, environment.clone(), &kinds).unwrap();
    assert_eq!(
        lines(&news),
        [
            "IssueLabeled #5 qing mia",
            "IssueAssigned #5 octocat ",
            "IssueCommented #5 octocat ",
            "IssueOpened #6 octocat ",
        ]
    );
    let url = "http://github.localhost/ashes/decoder/issues/5";
    assert_eq!((&*news.events[0].url, &*news.events[0].text), (url, ""));
    let text = &news.events[2].text;
    assert!(text.starts_with("解解") && text.ends_with('…'));
    assert_eq!(text.chars().count(), 4001);

    let news = look(&user, environment, &[EventKind::IssueOpened]).unwrap();
    assert_eq!(lines(&news), ["IssueOpened #6 octocat "]);
    let wanted = server.wanted().pop().unwrap();
    assert_eq!(
        (&wanted["pulls"], &wanted["issues"]),
        (&json!(false), &json!(true))
    );
}

#[test]
fn checks_are_finished_when_the_last_one_is_and_again_when_they_run_anew() {
    let (user, server) = begin();
    let environment = server.sign_in(&user);
    let run = |name: &str, conclusion: &str, completed: &str| {
        json!({
            "__typename": "CheckRun", "name": name, "status": "COMPLETED",
            "conclusion": conclusion, "completedAt": completed,
        })
    };
    let tested = run("test", "FAILURE", "2026-12-23T18:10:00Z");
    let linted = run("lint", "SUCCESS", "2026-12-23T18:20:00Z");
    let running = json!({
        "__typename": "CheckRun", "name": "lint", "status": "IN_PROGRESS",
        "conclusion": null, "completedAt": null,
    });
    let status = |state: &str| {
        json!({
            "__typename": "StatusContext", "context": "ci/other", "state": state,
            "createdAt": "2026-12-23T18:15:00Z",
        })
    };
    let seen = |checks: Value| {
        let checks = json!({ "statusCheckRollup": { "contexts": { "nodes": checks } } });
        let pull_request = with(pull_request(7, "Decode faster"), checks);
        server.answer_with(happened(
            json!({ "pullRequests": { "nodes": [pull_request] } }),
        ));
        look(&user, environment.clone(), &[EventKind::ChecksFinished]).unwrap()
    };

    assert_eq!(lines(&seen(json!([]))), [""; 0]);
    assert_eq!(
        lines(&seen(json!([tested, running, status("SUCCESS")]))),
        [""; 0]
    );
    assert_eq!(
        lines(&seen(json!([tested, linted, status("PENDING")]))),
        [""; 0]
    );
    let first = seen(json!([tested, linted, status("ERROR")]));
    let failed = ["ChecksFinished #7 - failed: test, ci/other"];
    assert_eq!(lines(&first), failed);
    assert_eq!(first.events[0].at, at("2026-12-23T18:20:00Z"));
    let again = seen(json!([tested, linted, status("ERROR")]));
    assert_eq!(first, again);

    let passed = run("test", "SUCCESS", "2026-12-23T18:30:00Z");
    let second = seen(json!([passed, linted, status("SUCCESS")]));
    assert_eq!(lines(&second), ["ChecksFinished #7 - passed"]);
    assert_ne!(first.events[0].id, second.events[0].id);
}

#[test]
fn a_limit_says_until_when_to_wait() {
    let (user, server) = begin();
    let environment = server.sign_in(&user);
    let until = |status, headers: &str, body| {
        server.answer_with(Answer {
            status,
            headers: format!("{DATE}{headers}"),
            body,
        });
        match look(&user, environment.clone(), &EventKind::ALL) {
            Err(Error::Limited { until }) => Some(until),
            Err(Error::Failed { said, .. }) => {
                assert!(said.contains("too much"), "{said}");
                None
            }
            other => panic!("{other:?}"),
        }
    };
    let errors = json!({ "errors": [{ "type": "RATE_LIMITED", "message": "too much" }] });
    let message = json!({ "message": "too much" });
    let used_up = "X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 1798054200\r\n";
    let reset = at("2026-12-23T19:30:00Z");
    assert_eq!(until("200 OK", used_up, errors.clone()), Some(reset));
    assert_eq!(
        until("403 Forbidden", used_up, message.clone()),
        Some(reset)
    );
    let soon = "Retry-After: 90\r\nX-RateLimit-Remaining: 12\r\n";
    let in_90_seconds = Some(at("2026-12-23T19:01:30Z"));
    assert_eq!(
        until("429 Too Many Requests", soon, message.clone()),
        in_90_seconds
    );
    // GitHub does not always say how long.
    let some_left = "X-RateLimit-Remaining: 12\r\nX-RateLimit-Reset: 1798054200\r\n";
    assert_eq!(until("403 Forbidden", some_left, message), None);
}

#[test]
fn whatever_keeps_mia_from_looking_has_a_name() {
    let (user, server) = begin();
    // The search path is that of mia, and not of the system.
    let mut without = server.environment(&user);
    without.push(("PATH".into(), user.folder.join("nothing").into()));
    let error = look(&user, without, &EventKind::ALL).unwrap_err();
    assert!(matches!(error, Error::NotInstalled("gh")), "{error:?}");

    let error = look(&user, server.environment(&user), &EventKind::ALL).unwrap_err();
    assert!(matches!(error, Error::SignedOut), "{error:?}");

    let environment = server.sign_in(&user);
    server.answer_with(Answer {
        status: "401 Unauthorized",
        headers: DATE.into(),
        body: json!({ "message": "Bad credentials" }),
    });
    let error = look(&user, environment.clone(), &EventKind::ALL).unwrap_err();
    assert!(matches!(error, Error::SignedOut), "{error:?}");

    server.answer_with(Answer {
        status: "200 OK",
        headers: DATE.into(),
        body: json!({
            "data": { "repository": null },
            "errors": [{ "type": "NOT_FOUND", "message": "There is no such repository" }],
        }),
    });
    let error = look(&user, environment.clone(), &EventKind::ALL).unwrap_err();
    assert!(
        error.to_string().contains("There is no such repository"),
        "{error}"
    );

    server.break_down();
    let error = look(&user, environment, &EventKind::ALL).unwrap_err();
    assert!(matches!(error, Error::Failed { .. }), "{error:?}");

    let nowhere = User::new();
    let environment = server.sign_in(&nowhere);
    let error = look(&nowhere, environment, &EventKind::ALL).unwrap_err();
    assert!(matches!(error, Error::Failed { .. }), "{error:?}");
}
