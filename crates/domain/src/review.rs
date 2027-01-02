//! What a worker has changed, as the user looks at it, and what becomes of it.

use std::{path::PathBuf, sync::Arc};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{ChangeKind, CommitId, PullRequest, Worktree, any_path};

/// All that a worker did, committed or not, or what is not committed in the project's own folder, as
/// it was at one moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub snapshot: Snapshot,
    /// What the files are compared with: the last commit that the work shares with its target,
    /// so that what others did in the meantime is no part of it. In the project's own folder it is
    /// the one that is checked out, and `None` before the first.
    pub base: Option<CommitId>,
    pub files: Vec<ChangedFile>,
    /// Those files, and others, whose last changes are in no commit yet.
    #[serde(with = "any_path::list")]
    pub uncommitted: Vec<PathBuf>,
    /// Folders with a repository of their own, for example a clone the agent made. Their content
    /// is not shown, and no commit will hold it.
    #[serde(with = "any_path::list")]
    pub repositories: Vec<PathBuf>,
}

/// Tells one state of a worktree from every other. Whoever does something with changes names the
/// one they have seen, so that nothing happens to what they have not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The commit that is checked out.
    pub head: Option<CommitId>,
    /// All files together, as git names them.
    pub tree: String,
}

/// What happened to one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    /// Where the file is, or was if it is deleted, starting from the worktree. Names can hold
    /// anything but NUL, also line ends and bytes that are not UTF-8.
    #[serde(with = "any_path")]
    pub path: PathBuf,
    pub kind: ChangeKind,
    pub file: FileKind,
    /// What it was before, if that was something else.
    pub was: Option<FileKind>,
    pub content: Content,
    /// What was in it before and what is now, as git names it: another name for another content.
    pub before: Option<String>,
    pub after: Option<String>,
}

impl ChangedFile {
    /// What it is called in a tree of files and in the user's notes. It tells every two files
    /// apart, also those whose names are no text.
    pub fn id(&self) -> String {
        format!("{:?}", self.path)
    }

    /// Its name without the folder.
    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    File,
    Executable,
    /// A symbolic link. Its content is where it points, and nobody has followed it.
    Link,
    /// A submodule. Its content is the commit it is at.
    Repository,
}

/// What there is to see of a changed file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Content {
    /// The number of lines added and removed. Both are 0 if only the name or the kind of the
    /// file changed.
    Text { added: usize, removed: usize },
    /// Sizes in bytes.
    Binary { before: u64, after: u64 },
    /// Text or not, it is too large to be compared. Sizes in bytes.
    TooLarge { before: u64, after: u64 },
    /// Another commit of a submodule.
    Repository,
}

/// How changes relate to their target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Standing {
    /// There are none.
    Nothing,
    /// Merging would change nothing: the target has all of it, no matter in which commits.
    Contained,
    /// They can be merged. That takes a commit of its own if the target has moved on.
    Clean { target_has_moved: bool },
    /// Both sides have changed these files, and git cannot tell what they should become.
    Conflicts(#[serde(with = "any_path::list")] Vec<PathBuf>),
    /// There is no branch to merge into: the project was on none, or it no longer exists.
    NoTarget,
    /// They are in the project's own folder already and only not committed. What becomes of them is
    /// up to the user. `None` if no branch is checked out there.
    InPlace { branch: Option<String> },
}

/// Changes as they are shown to the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub changes: Arc<Changes>,
    pub standing: Standing,
}

/// What exists only in a worktree, and is gone once that is removed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loss {
    /// Files whose changes are in no commit.
    #[serde(with = "any_path::list")]
    pub files: Vec<PathBuf>,
    /// Commits that are on no other branch, on no tag, and on no remote as far as is known.
    /// The newest comes first.
    pub commits: Vec<Commit>,
    /// Folders with a repository of their own: submodules and what the agent has cloned or
    /// begun. Mia does not look into them, so it cannot say whether anything in them is new.
    #[serde(with = "any_path::list")]
    pub repositories: Vec<PathBuf>,
    /// Files, and whole folders where possible, that git was told to ignore: mostly what
    /// builds leave behind.
    #[serde(with = "any_path::list")]
    pub ignored: Vec<PathBuf>,
    /// The content of all files, as git names it.
    pub tree: Option<String>,
}

/// A worktree that belongs to no session any more, with work in it that is nowhere else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leftover {
    pub worktree: Worktree,
    /// Never empty: what loses nothing goes by itself.
    pub loss: Loss,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub id: CommitId,
    /// The first line of its message.
    pub subject: String,
}

/// The way of a worker's changes from the end of its job on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Landing {
    pub state: LandingState,
    /// When the changes came into this state.
    pub since: Timestamp,
    /// How large they are.
    pub extent: Extent,
    /// The one they were last proposed in, also while the worker goes on with them.
    #[serde(default)]
    pub pull_request: Option<PullRequest>,
    /// Commit merged into the target branch when `state == LandingState::Decided(Fate::Merged)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_commit: Option<CommitId>,
    /// Target branch into which the changes were (or are to be) merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_branch: Option<String>,
    /// Any git hurdle (conflicts or dirty checkout) that prevented automatic merging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hurdle: Option<Hurdle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandingState {
    /// The bot has the report and says first what it thinks of it.
    WithBot,
    /// Only the user can say what becomes of them.
    Undecided,
    Decided(Fate),
}

/// What the user has decided about changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fate {
    /// They stay where they are for now.
    PutOff,
    /// The worker goes on with them.
    SentBack,
    /// They are in a pull request.
    Proposed,
    /// They are in the target, or where their pull request was to go.
    Merged,
    Discarded,
}

/// The size of changes in a few numbers, and which changes these are.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extent {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
    pub snapshot: Snapshot,
}

/// Why changes did not get where the user wants them. Nothing is lost then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Hurdle {
    /// They are no longer what the user has seen.
    #[error("the changes are others by now")]
    Changed,
    /// The worktree is no longer there.
    #[error("there are no changes any more")]
    Gone,
    #[error("the user has not trusted the project")]
    NotTrusted,
    #[error("both sides have changed the same places")]
    Conflicts(#[serde(with = "any_path::list")] Vec<PathBuf>),
    /// The target is checked out in `folder`, where these files have changes that merging would
    /// overwrite.
    #[error("uncommitted changes in `{}` are in the way", .folder.display())]
    InTheWay {
        #[serde(with = "any_path")]
        folder: PathBuf,
        #[serde(with = "any_path::list")]
        files: Vec<PathBuf>,
    },
    #[error("there is no branch to merge into")]
    NoTarget,
    #[error("there is no remote to push to")]
    NoRemote,
    #[error("`{0}` is not installed")]
    NotInstalled(String),
    #[error("the GitHub CLI is not signed in")]
    SignedOut,
    /// Git does not know in whose name to commit.
    #[error("git has no name and email address for commits")]
    NoAuthor,
    #[error("the disk is full")]
    DiskFull,
    /// Whatever has made this file is at work in the repository, or was cut off there.
    #[error("the repository is locked by `{}`", .0.display())]
    Locked(#[serde(with = "any_path")] PathBuf),
    #[error("there is no git repository in the project's folder")]
    NoRepository,
    /// In the program's words, which are meant for the user.
    #[error("{0}")]
    Failed(String),
}

impl Changes {
    pub fn extent(&self) -> Extent {
        let mut extent = Extent {
            files: self.files.len(),
            snapshot: self.snapshot.clone(),
            ..Extent::default()
        };
        for file in &self.files {
            if let Content::Text { added, removed } = file.content {
                extent.added += added;
                extent.removed += removed;
            }
        }
        extent
    }
}

impl Loss {
    /// Whether nothing is lost but ignored files.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.commits.is_empty() && self.repositories.is_empty()
    }

    /// Whether whoever agreed to `self` knew about everything in `now`.
    pub fn covers(&self, now: &Self) -> bool {
        now.is_empty()
            || self.tree == now.tree
                && self.commits == now.commits
                && self.repositories == now.repositories
    }
}

impl Landing {
    /// The worker has ended its job and left these changes.
    pub fn new(extent: Extent, now: Timestamp) -> Self {
        Self {
            state: LandingState::WithBot,
            since: now,
            extent,
            pull_request: None,
            merged_commit: None,
            target_branch: None,
            hurdle: None,
        }
    }

    pub fn enter(&mut self, state: LandingState, now: Timestamp) {
        if self.state != state {
            self.state = state;
            self.since = now;
        }
    }

    /// Whether there is nothing left to be done with the changes.
    pub fn is_over(&self) -> bool {
        matches!(
            self.state,
            LandingState::Decided(Fate::Merged | Fate::Discarded)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loss(tree: &str) -> Loss {
        Loss {
            files: vec!["a".into()],
            tree: Some(tree.into()),
            ..Loss::default()
        }
    }

    #[test]
    fn an_agreement_covers_what_was_named_and_ignored_files() {
        let agreed = loss("1");
        let with_logs = Loss {
            ignored: vec!["x.log".into()],
            ..loss("1")
        };
        assert!(agreed.covers(&with_logs));
        assert!(!agreed.covers(&loss("2")));
        assert!(!Loss::default().covers(&agreed));
        assert!(Loss::default().covers(&Loss {
            files: Vec::new(),
            ..with_logs
        }));
    }

    #[test]
    fn the_extent_counts_lines_of_text_only() {
        let file = |content| ChangedFile {
            path: "a".into(),
            kind: ChangeKind::Edited,
            file: FileKind::File,
            was: None,
            content,
            before: None,
            after: None,
        };
        let text = |added, removed| file(Content::Text { added, removed });
        let (before, after) = (3, 5);
        let changes = Changes {
            snapshot: Snapshot::default(),
            base: Some(CommitId("1".into())),
            files: vec![
                text(3, 1),
                text(2, 0),
                file(Content::Binary { before, after }),
            ],
            uncommitted: Vec::new(),
            repositories: Vec::new(),
        };
        let extent = changes.extent();
        assert_eq!((extent.files, extent.added, extent.removed), (3, 5, 1));
    }
}
