use jiff::Timestamp;
use mia_domain::{Checks, CommitId, PullRequest, PullRequestState, Reviewed, Worktree};
use serde::{Deserialize, de::DeserializeOwned};

use crate::{
    Error, Git,
    git::{Place, line},
    program::Call,
};

/// What `gh` is asked for about a pull request: the fields of [`Answer`].
const FIELDS: &str = "number,url,baseRefName,state,isDraft,headRefOid,reviewDecision,\
                      reviewRequests,statusCheckRollup";

/// The exit code with which `gh` asks for a sign-in.
pub(crate) const SIGN_IN: i32 = 4;

/// GitHub, through the user's own `gh` and as whoever is signed in there.
#[derive(Clone)]
pub struct GitHub {
    git: Git,
}

impl GitHub {
    pub fn new(git: Git) -> Self {
        Self { git }
    }

    /// Pushes a commit of the worktree and opens a pull request into the target, or into the
    /// repository's default branch if there is no target. If there is an open one for the
    /// branch already, that is returned instead, with the new commits.
    ///
    /// Nothing is pushed if `gh` is missing, signed out or cannot reach GitHub. If only the last
    /// step fails, the branch is pushed, and trying again goes on from there. Pushing runs the
    /// user's hook, as described for [`Git::push`].
    pub fn open(
        &self,
        worktree: &Worktree,
        commit: &CommitId,
        title: &str,
        body: &str,
    ) -> Result<PullRequest, Error> {
        let place = Place::Worktree(worktree);
        let branch = self.git.branch(place)?.ok_or(Error::NoBranch)?;
        let call = self.call(place, ["pr", "list"]).args([
            "--state=open",
            "--limit=1",
            &format!("--head={branch}"),
            &format!("--json={FIELDS}"),
        ]);
        let open: Vec<Answer> = json(call)?;
        self.git.push(worktree, commit)?;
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
    base_ref_name: String,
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
            checks: sum(&answer.status_check_rollup.unwrap_or_default()),
            review: match &*answer.review_decision {
                "APPROVED" => Reviewed::Approved,
                "CHANGES_REQUESTED" => Reviewed::ChangesRequested,
                "" if answer.review_requests.is_empty() => Reviewed::NotAsked,
                _ => Reviewed::Wanted,
            },
            number: answer.number,
            url: answer.url,
            base: answer.base_ref_name,
            head: answer.head_ref_oid,
        }
    }
}

/// All checks of a commit taken together.
pub(crate) fn sum(checks: &[Check]) -> Checks {
    if checks.is_empty() {
        return Checks::None;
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
        (false, _) => Checks::Failing(failing),
        (true, true) => Checks::Running,
        (true, false) => Checks::Passing,
    }
}
