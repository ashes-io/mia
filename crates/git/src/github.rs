use jiff::Timestamp;
use mia_domain::{CommitId, Worktree};
use serde::{Deserialize, de::DeserializeOwned};

use crate::{
    Error, Git,
    git::{Place, line},
    program::Call,
};

/// What `gh` is asked for about a pull request: the fields of [`Answer`].
const FIELDS: &str = "number,url,state,isDraft,headRefOid,reviewDecision,reviewRequests,\
                      statusCheckRollup";

/// The exit code with which `gh` asks for a sign-in.
pub(crate) const SIGN_IN: i32 = 4;

/// GitHub, through the user's own `gh` and as whoever is signed in there.
#[derive(Clone)]
pub struct GitHub {
    git: Git,
}

/// A pull request at the moment it was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub url: String,
    pub state: PullRequestState,
    /// Its last commit. When the pull request is merged and this is also the last commit of a
    /// worktree, all of that work is in the target, however it was merged.
    pub head: CommitId,
    pub checks: Checks,
    pub review: Review,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullRequestState {
    Draft,
    Open,
    Merged,
    /// Closed without being merged.
    Closed,
}

/// All checks of the last commit taken together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checks {
    /// There are none, or none has been announced yet.
    None,
    Running,
    Passing,
    /// The names of those that did not succeed. Others may still be running.
    Failing(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Review {
    /// Nobody was asked, and the repository does not require one.
    NotAsked,
    Wanted,
    Approved,
    ChangesRequested,
}

impl GitHub {
    pub fn new(git: Git) -> Self {
        Self { git }
    }

    /// Pushes what is committed and opens a pull request into the target, or into the
    /// repository's default branch if there is no target. If there is an open one for the
    /// branch already, that is returned instead, with the new commits.
    ///
    /// Nothing is pushed if `gh` is missing, signed out or cannot reach GitHub. If only the last
    /// step fails, the branch is pushed, and trying again goes on from there. Pushing runs the
    /// user's hook, as described for [`Git::push`].
    pub fn open(&self, worktree: &Worktree, title: &str, body: &str) -> Result<PullRequest, Error> {
        let place = Place::Worktree(worktree);
        let branch = self.git.branch(place)?.ok_or(Error::NoBranch)?;
        let call = self.call(place, ["pr", "list"]).args([
            "--state=open",
            "--limit=1",
            &format!("--head={branch}"),
            &format!("--json={FIELDS}"),
        ]);
        let open: Vec<Answer> = json(call)?;
        self.git.push(worktree)?;
        if let Some(pull_request) = open.into_iter().next() {
            return self.pull_request(&pull_request.url);
        }
        // Where the branch was pushed to, a fork for example, `gh` finds out from git.
        let base = worktree.target.as_ref();
        let call = self
            .call(place, ["pr", "create"])
            .args([format!("--title={title}"), "--body-file=-".into()])
            .args(base.map(|target| format!("--base={target}")))
            .input(body);
        let url = output(call)?;
        self.pull_request(&String::from_utf8_lossy(line(&url)))
    }

    /// Looks at a pull request. Safe before the user trusts a project, because it uses none.
    pub fn pull_request(&self, url: &str) -> Result<PullRequest, Error> {
        let call = self.call(Place::Folder("/".as_ref()), ["pr", "view"]);
        let fields = format!("--json={FIELDS}");
        let answer: Answer = json(call.args([&fields, "--", url]))?;
        Ok(answer.into())
    }

    /// Prepares a command of `gh`. It never asks anything.
    pub(crate) fn call(&self, place: Place, command: [&str; 2]) -> Call {
        self.git
            .program("gh", place)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .args(command)
    }
}

fn output(call: Call) -> Result<Vec<u8>, Error> {
    let done = call.run()?;
    match done.code {
        Some(0) => Ok(done.output),
        Some(SIGN_IN) => Err(Error::SignedOut),
        _ => Err(done.failure()),
    }
}

fn json<T: DeserializeOwned>(call: Call) -> Result<T, Error> {
    Ok(serde_json::from_slice(&output(call)?).map_err(std::io::Error::from)?)
}

/// A pull request in the words of `gh --json`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    number: u64,
    url: String,
    state: String,
    is_draft: bool,
    head_ref_oid: CommitId,
    review_decision: String,
    review_requests: Vec<serde_json::Value>,
    status_check_rollup: Option<Vec<Check>>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
pub(crate) enum Check {
    CheckRun {
        name: String,
        status: String,
        conclusion: Option<String>,
        completed_at: Option<Timestamp>,
    },
    StatusContext {
        context: String,
        state: String,
        created_at: Option<Timestamp>,
    },
}

impl Check {
    pub fn is_over(&self) -> bool {
        match self {
            Self::CheckRun { status, .. } => status == "COMPLETED",
            Self::StatusContext { state, .. } => !matches!(&**state, "EXPECTED" | "PENDING"),
        }
    }

    pub fn ended_at(&self) -> Option<Timestamp> {
        match self {
            Self::CheckRun { completed_at, .. } => *completed_at,
            Self::StatusContext { created_at, .. } => *created_at,
        }
    }
}

impl From<Answer> for PullRequest {
    fn from(answer: Answer) -> Self {
        Self {
            state: match &*answer.state {
                "MERGED" => PullRequestState::Merged,
                "CLOSED" => PullRequestState::Closed,
                _ if answer.is_draft => PullRequestState::Draft,
                _ => PullRequestState::Open,
            },
            checks: Checks::sum(&answer.status_check_rollup.unwrap_or_default()),
            review: match &*answer.review_decision {
                "APPROVED" => Review::Approved,
                "CHANGES_REQUESTED" => Review::ChangesRequested,
                "" if answer.review_requests.is_empty() => Review::NotAsked,
                _ => Review::Wanted,
            },
            number: answer.number,
            url: answer.url,
            head: answer.head_ref_oid,
        }
    }
}

impl Checks {
    pub(crate) fn sum(checks: &[Check]) -> Self {
        if checks.is_empty() {
            return Self::None;
        }
        let mut running = false;
        let mut failing = Vec::new();
        for check in checks {
            let (name, result) = match check {
                Check::CheckRun {
                    name, conclusion, ..
                } => (name, conclusion.as_deref()),
                Check::StatusContext { context, state, .. } => (context, Some(&**state)),
            };
            if !check.is_over() {
                running = true;
            } else if !matches!(result, Some("SUCCESS" | "NEUTRAL" | "SKIPPED")) {
                failing.push(name.clone());
            }
        }
        match (failing.is_empty(), running) {
            (false, _) => Self::Failing(failing),
            (true, true) => Self::Running,
            (true, false) => Self::Passing,
        }
    }
}
