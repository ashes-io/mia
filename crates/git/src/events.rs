use std::{
    collections::{BTreeSet, HashMap},
    io,
};

use jiff::{SignedDuration, Timestamp, fmt::rfc2822};
use mia_domain::{Detail, EventKind, GitHubEvent, TrustedFolder};
use serde::Deserialize;

use crate::{
    Checks, Error, GitHub,
    git::Place,
    github::{Check, SIGN_IN},
    program::Call,
};

/// Asks in one go for whatever has changed lately. Unlike GitHub's own list of events, which can
/// be hours late and knows nothing of checks, this is always up to date.
///
/// shortcut: of more than 50 pull requests or 50 issues that have changed since the last time,
/// and of more than 20 comments and the like on one of them, only the latest are seen. Read
/// further pages when a repository is that busy.
const QUERY: &str = include_str!("events.graphql");

/// How much of a text is passed on, in characters.
const TEXT: usize = 4000;

/// What has happened on GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct News {
    /// When GitHub said so, by its own clock.
    pub at: Timestamp,
    /// The oldest first.
    pub events: Vec<GitHubEvent>,
}

impl GitHub {
    /// What of these kinds has happened since then in the repository on GitHub that a project
    /// belongs to. For a fork that is the repository it was forked from, if a remote leads there.
    ///
    /// This costs about 3 of the 5000 points that GitHub gives a user every hour. When they are
    /// used up, the error is [`Error::Limited`].
    //
    // shortcut: `gh` asks the server it takes for the usual one, so a user who is signed in at
    // github.com and at a server of their company sees only the projects on the first. Find out
    // the server from the remote when someone has both.
    pub fn events(
        &self,
        project: &TrustedFolder,
        kinds: &BTreeSet<EventKind>,
        since: Timestamp,
    ) -> Result<News, Error> {
        use EventKind::*;
        let wants = |some: &[EventKind]| some.iter().any(|kind| kinds.contains(kind));
        let issues = wants(&[IssueOpened, IssueCommented, IssueLabeled, IssueAssigned]);
        let pulls = wants(&[
            PullRequestOpened,
            PullRequestReviewed,
            PullRequestCommented,
            PullRequestClosed,
            ChecksFinished,
        ]);
        let call = self.call(Place::Folder(project.path()), ["api", "graphql"]);
        let call = call.args([
            "--include",
            "--field=owner={owner}",
            "--field=name={repo}",
            &format!("--field=pulls={pulls}"),
            &format!("--field=issues={issues}"),
            &format!("--raw-field=since={since}"),
            &format!("--raw-field=query={QUERY}"),
        ]);
        let (at, answer) = ask(call)?;
        let Answer { data } = serde_json::from_slice(&answer).map_err(io::Error::from)?;

        let me = Some(data.viewer.login);
        let mut events = Vec::new();
        for issue in data.repository.issues.nodes {
            issue.tell(&me, &mut events);
        }
        for pull_request in data.repository.pull_requests.nodes {
            pull_request.tell(&me, &mut events);
        }
        events.retain(|event| event.at >= since && kinds.contains(&event.kind));
        events.sort_by_key(|event| event.at);
        for event in &mut events {
            event.by_user = event.by == me;
        }
        Ok(News { at, events })
    }
}

/// Runs `gh api --include`. Returns when GitHub answered, and what.
fn ask(call: Call) -> Result<(Timestamp, Vec<u8>), Error> {
    let done = call.run()?;
    if done.code == Some(SIGN_IN) {
        return Err(Error::SignedOut);
    }
    // Without an answer there is only what `gh` says itself.
    let Some(head) = Head::read(&done.output) else {
        return Err(done.failure());
    };
    if head.status == 401 {
        return Err(Error::SignedOut);
    }
    if done.code != Some(0) {
        return Err(match head.limit() {
            Some(until) => Error::Limited { until },
            None => done.failure(),
        });
    }
    let at = head.date();
    let at = at.ok_or_else(|| io::Error::other("GitHub does not say what time it is"))?;
    Ok((at, head.body.to_vec()))
}

/// What comes before the answer itself.
struct Head<'a> {
    status: u16,
    /// By their names in lower case.
    fields: HashMap<String, &'a str>,
    body: &'a [u8],
}

impl<'a> Head<'a> {
    fn read(output: &'a [u8]) -> Option<Self> {
        let end = output.windows(4).position(|bytes| bytes == b"\r\n\r\n")?;
        let mut lines = str::from_utf8(&output[..end]).ok()?.lines();
        let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
        let fields = lines.filter_map(|line| line.split_once(':'));
        Some(Self {
            status,
            fields: fields
                .map(|(name, value)| (name.to_lowercase(), value.trim()))
                .collect(),
            body: &output[end + 4..],
        })
    }

    fn date(&self) -> Option<Timestamp> {
        let date = rfc2822::parse(self.fields.get("date")?).ok()?;
        Some(date.timestamp())
    }

    /// When GitHub wants to be asked again, if it is a limit that kept it from answering.
    fn limit(&self) -> Option<Timestamp> {
        let number = |name| self.fields.get(name)?.parse::<i64>().ok();
        if let Some(seconds) = number("retry-after") {
            let until = self.date()?.checked_add(SignedDuration::from_secs(seconds));
            return until.ok();
        }
        let is_used_up = number("x-ratelimit-remaining") == Some(0);
        let reset = number("x-ratelimit-reset").filter(|_| is_used_up)?;
        Timestamp::from_second(reset).ok()
    }
}

#[derive(Deserialize)]
struct Answer {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    viewer: Account,
    repository: Repository,
}

#[derive(Deserialize)]
struct Account {
    login: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Repository {
    pull_requests: List<PullRequest>,
    issues: List<Issue>,
}

#[derive(Deserialize)]
struct List<T> {
    nodes: Vec<T>,
}

impl<T> Default for List<T> {
    fn default() -> Self {
        Self { nodes: Vec::new() }
    }
}

/// An issue, or that which a pull request has in common with one.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    number: u64,
    title: String,
    labels: Option<List<Label>>,
    #[serde(flatten)]
    opening: Contribution,
    created_at: Timestamp,
    timeline_items: List<Change>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    #[serde(flatten)]
    issue: Issue,
    is_draft: bool,
    state: String,
    closed_at: Option<Timestamp>,
    merged_by: Option<Account>,
    head_ref_oid: String,
    status_check_rollup: Option<Rollup>,
}

#[derive(Deserialize)]
struct Rollup {
    contexts: List<Check>,
}

#[derive(Deserialize)]
struct Label {
    name: String,
}

/// Something that someone has written.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contribution {
    id: String,
    url: String,
    body: String,
    /// `None` if the account is gone.
    author: Option<Account>,
    author_association: String,
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum Change {
    IssueComment {
        #[serde(flatten)]
        comment: Contribution,
        created_at: Timestamp,
    },
    PullRequestReview {
        #[serde(flatten)]
        review: Contribution,
        /// `None` as long as the reviewer is not done.
        submitted_at: Option<Timestamp>,
        state: String,
    },
    LabeledEvent {
        id: String,
        created_at: Timestamp,
        actor: Option<Account>,
        label: Label,
    },
    AssignedEvent {
        id: String,
        created_at: Timestamp,
        actor: Option<Account>,
        assignee: Option<Assignee>,
    },
}

#[derive(Deserialize)]
struct Assignee {
    /// Bots and teams are not asked for theirs.
    login: Option<String>,
}

impl Contribution {
    /// The event that consists in this having been written.
    fn complete(&self, event: GitHubEvent) -> GitHubEvent {
        let body = self.body.trim();
        let text = match body.char_indices().nth(TEXT) {
            Some((end, _)) => format!("{}…", &body[..end]),
            None => body.into(),
        };
        GitHubEvent {
            id: self.id.clone(),
            url: self.url.clone(),
            by: login(&self.author),
            standing: Some(self.author_association.clone()),
            text,
            ..event
        }
    }
}

impl Issue {
    /// Adds what has happened to it.
    fn tell(self, me: &Option<String>, events: &mut Vec<GitHubEvent>) {
        let opened = self.event(EventKind::IssueOpened, "", self.created_at);
        events.push(self.opening.complete(opened));
        self.tell_changes(EventKind::IssueCommented, me, events);
    }

    fn tell_changes(
        &self,
        commented: EventKind,
        me: &Option<String>,
        events: &mut Vec<GitHubEvent>,
    ) {
        for change in &self.timeline_items.nodes {
            events.extend(match change {
                Change::IssueComment {
                    comment,
                    created_at,
                } => Some(comment.complete(self.event(commented, "", *created_at))),
                Change::PullRequestReview {
                    review,
                    submitted_at,
                    state,
                } => submitted_at.map(|at| GitHubEvent {
                    detail: match &**state {
                        "APPROVED" => Some(Detail::Approved),
                        "CHANGES_REQUESTED" => Some(Detail::ChangesRequested),
                        _ => None,
                    },
                    ..review.complete(self.event(EventKind::PullRequestReviewed, "", at))
                }),
                Change::LabeledEvent {
                    id,
                    created_at,
                    actor,
                    label,
                } => Some(GitHubEvent {
                    by: login(actor),
                    detail: Some(Detail::Label(label.name.clone())),
                    ..self.event(EventKind::IssueLabeled, id, *created_at)
                }),
                Change::AssignedEvent {
                    id,
                    created_at,
                    actor,
                    assignee,
                } => {
                    let is_mine = assignee.as_ref().is_some_and(|it| it.login == *me);
                    is_mine.then(|| GitHubEvent {
                        by: login(actor),
                        ..self.event(EventKind::IssueAssigned, id, *created_at)
                    })
                }
            });
        }
    }

    fn event(&self, kind: EventKind, id: &str, at: Timestamp) -> GitHubEvent {
        let labels = self.labels.iter().flat_map(|labels| &labels.nodes);
        GitHubEvent {
            id: id.into(),
            at,
            kind,
            number: self.number,
            title: self.title.clone(),
            url: self.opening.url.clone(),
            labels: labels.map(|label| label.name.clone()).collect(),
            by: None,
            standing: None,
            by_user: false,
            detail: None,
            text: String::new(),
        }
    }
}

impl PullRequest {
    fn tell(self, me: &Option<String>, events: &mut Vec<GitHubEvent>) {
        let issue = &self.issue;
        let opened = issue.event(EventKind::PullRequestOpened, "", issue.created_at);
        events.push(GitHubEvent {
            detail: self.is_draft.then_some(Detail::Draft),
            ..issue.opening.complete(opened)
        });
        issue.tell_changes(EventKind::PullRequestCommented, me, events);
        if let Some(at) = self.closed_at {
            // It can be opened and closed again.
            let id = format!("{} closed {at}", issue.opening.id);
            events.push(GitHubEvent {
                by: login(&self.merged_by),
                detail: Some(match &*self.state {
                    "MERGED" => Detail::Merged,
                    _ => Detail::NotMerged,
                }),
                ..issue.event(EventKind::PullRequestClosed, &id, at)
            });
        }
        events.extend(self.checks_finished());
    }

    fn checks_finished(&self) -> Option<GitHubEvent> {
        let checks = &self.status_check_rollup.as_ref()?.contexts.nodes;
        if !checks.iter().all(Check::is_over) {
            return None;
        }
        let at = checks.iter().filter_map(Check::ended_at).max()?;
        // They can run again for the same commit.
        let id = format!("{} checked {at}", self.head_ref_oid);
        Some(GitHubEvent {
            detail: Some(match Checks::sum(checks) {
                Checks::Failing(names) => Detail::ChecksFailed(names),
                _ => Detail::ChecksPassed,
            }),
            ..self.issue.event(EventKind::ChecksFinished, &id, at)
        })
    }
}

fn login(account: &Option<Account>) -> Option<String> {
    account.as_ref().map(|account| account.login.clone())
}
