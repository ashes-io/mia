use std::{io, path::PathBuf};

use jiff::Timestamp;
use mia_domain::Hurdle;

/// Why something did not happen. Unless a function says otherwise, nothing has changed then.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("canceled")]
    Canceled,
    /// The program is not on the user's `PATH`.
    #[error("`{0}` is not installed")]
    NotInstalled(&'static str),
    #[error("git {0} is too old: mia needs 2.38 or newer")]
    TooOld(String),
    #[error("the folder is not in a git repository")]
    NotARepository,
    #[error("the repository has no commits yet")]
    NoCommits,
    #[error("the folder `{}` does not exist", .0.display())]
    NoFolder(PathBuf),
    /// The worktree is on no branch, for example in the middle of a rebase.
    #[error("the worktree is on no branch")]
    NoBranch,
    /// The project was on no branch, or that branch no longer exists.
    #[error("there is no branch to merge into")]
    NoTarget,
    /// The repository knows no remote, or several and none of them is the usual one.
    #[error("there is no remote to push to")]
    NoRemote,
    /// The worktree is no longer what the caller has seen. Look again, and ask the user again.
    #[error("the worktree has changed in the meantime")]
    Changed,
    /// Both sides changed these files, and git cannot tell what they should become.
    #[error("{} files are in conflict", .0.len())]
    Conflicts(Vec<PathBuf>),
    /// The target is checked out in `folder`, where these files have changes that merging would
    /// overwrite.
    #[error("uncommitted changes in `{}` are in the way", .folder.display())]
    InTheWay {
        folder: PathBuf,
        files: Vec<PathBuf>,
    },
    /// Git does not know in whose name to commit.
    #[error("git has no name and email address for commits")]
    NoAuthor,
    /// The user has not signed in with `gh auth login`.
    #[error("the GitHub CLI is not signed in")]
    SignedOut,
    /// GitHub has been asked too much, by whichever program.
    #[error("GitHub wants to be left alone until {until}")]
    Limited { until: Timestamp },
    /// The program refused. What it said is meant for the user, in the language of their system.
    #[error("`{command}` failed: {said}")]
    Failed { command: String, said: String },
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<Error> for Hurdle {
    fn from(error: Error) -> Self {
        match error {
            Error::Changed => Self::Changed,
            Error::NoFolder(_) => Self::Gone,
            Error::Conflicts(files) => Self::Conflicts(files),
            Error::InTheWay { folder, files } => Self::InTheWay { folder, files },
            Error::NoTarget => Self::NoTarget,
            Error::NoRemote => Self::NoRemote,
            Error::NotInstalled(program) => Self::NotInstalled(program.into()),
            Error::SignedOut => Self::SignedOut,
            Error::NoAuthor => Self::NoAuthor,
            other => Self::Failed(other.to_string()),
        }
    }
}
