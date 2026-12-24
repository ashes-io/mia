use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Where a worker does its job, or where the work of a mission comes together: a folder and a branch
/// of its own, apart from the user's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    /// Git's own folder of the project, which all its worktrees share.
    pub repository: PathBuf,
    /// The copy of the whole repository.
    pub path: PathBuf,
    /// Where the agent starts: the place of the project's folder in that copy.
    pub folder: PathBuf,
    pub branch: String,
    /// The commit the work began from.
    pub start: CommitId,
    /// The branch the work came from and is merged into. `None` if the project was on none.
    pub target: Option<String>,
    /// How many files the user had changed and not committed when the work began. The worker does
    /// not see those changes.
    #[serde(default)]
    pub left_out: usize,
}

/// Git's name for a commit, in full.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommitId(pub String);

impl std::fmt::Display for CommitId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
