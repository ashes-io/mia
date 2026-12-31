//! What differs in a checkout from its last commit.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use mia_domain::CommitId;

use crate::{
    Error, Git,
    git::{Place, path_from, separated},
    program::Call,
};

#[derive(Debug, Default)]
pub(crate) struct Status {
    /// `None` on a branch that has no commit yet.
    pub head: Option<CommitId>,
    /// Every path whose changes are not committed, staged or not.
    pub uncommitted: Vec<PathBuf>,
    /// Files that git found in conflict and nobody has settled.
    pub conflicts: Vec<PathBuf>,
    /// Folders with a repository of their own that the checkout's knows nothing about.
    pub repositories: Vec<PathBuf>,
    /// Files, and whole folders where possible, that git was told to ignore.
    pub ignored: Vec<PathBuf>,
    /// Files that git knows nothing about.
    untracked: Vec<PathBuf>,
    /// What is on the disk but not staged as it is there.
    unstaged: Vec<PathBuf>,
    /// What is staged and no longer on the disk.
    missing: Vec<PathBuf>,
}

impl Git {
    pub(crate) fn status(&self, place: Place) -> Result<Status, Error> {
        let call = self.call(place, "status").args([
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--ignored=matching",
            "--no-renames",
            // Looking further into submodules would obey their configuration.
            "--ignore-submodules=dirty",
        ]);
        Ok(Status::parse(&call.output()?))
    }

    /// Makes an index say what is on the disk, as `git add --all` would. Repositories that the
    /// agent has put into its worktree are left out: a commit could name them, but not hold them.
    /// What git cannot take in fails with [`Error::Unfit`].
    ///
    /// `on` completes the command, so that it can work on another index than the checkout's own.
    pub(crate) fn stage(
        &self,
        place: Place,
        status: &Status,
        on: impl Fn(Call) -> Call,
    ) -> Result<(), Error> {
        for (paths, how) in [
            // First, because a new file can take the place of a folder.
            (&status.missing, &["--force-remove"][..]),
            (&status.unstaged, &["--add", "--remove", "--replace"]),
        ] {
            if !paths.is_empty() {
                let call = self.call(place, "update-index");
                let call = call.args(how).args(["-z", "--stdin"]);
                let staged = on(call.input(separated(paths))).output();
                staged.map_err(|error| match error {
                    Error::Failed { .. } => Error::Unfit(error.to_string()),
                    error => error,
                })?;
            }
        }
        Ok(())
    }
}

impl Status {
    /// Keeps new files from being staged that together take more than `room` in bytes, or alone
    /// more than `most`. Says which they are, and how large.
    pub fn leave_large(&mut self, folder: &Path, most: u64, mut room: u64) -> Vec<(PathBuf, u64)> {
        let mut large = Vec::new();
        for path in &self.untracked {
            let Ok(file) = folder.join(path).symlink_metadata() else {
                continue;
            };
            match file.len() <= most.min(room) {
                true => room -= file.len(),
                false => large.push((path.clone(), file.len())),
            }
        }
        let left: HashSet<_> = large.iter().map(|(path, _)| path).collect();
        self.unstaged.retain(|path| !left.contains(path));
        large
    }

    /// Reads git's porcelain format, version 2. Records end in NUL, and the path is the last
    /// field of each.
    fn parse(output: &[u8]) -> Self {
        let mut status = Self::default();
        for record in output.split(|&byte| byte == 0) {
            let (kind, rest) = record.split_at(record.len().min(2));
            match kind {
                b"# " => {
                    if let Some(commit) = rest.strip_prefix(b"branch.oid ")
                        && commit != b"(initial)"
                    {
                        let commit = String::from_utf8_lossy(commit).into_owned();
                        status.head = Some(CommitId(commit));
                    }
                }
                b"? " => match rest.strip_suffix(b"/") {
                    Some(repository) => status.repositories.push(path_from(repository)),
                    None => {
                        status.uncommitted.push(path_from(rest));
                        status.untracked.push(path_from(rest));
                        status.unstaged.push(path_from(rest));
                    }
                },
                b"! " => status.ignored.push(path_from(rest)),
                b"1 " | b"u " => status.changed(kind == b"u ", rest),
                _ => {}
            }
        }
        // What was only unstaged is listed as deleted and as untracked.
        status.uncommitted.sort();
        status.uncommitted.dedup();
        status
    }

    /// `XY sub mH mI mW hH hI path`, or for a conflict `XY sub m1 m2 m3 mW h1 h2 h3 path`.
    fn changed(&mut self, in_conflict: bool, record: &[u8]) {
        let (fields, mode_on_disk) = if in_conflict { (10, 5) } else { (8, 4) };
        let fields: Vec<_> = record.splitn(fields, |&byte| byte == b' ').collect();
        let (Some(state), Some(mode), Some(path)) =
            (fields.first(), fields.get(mode_on_disk), fields.last())
        else {
            return;
        };
        let path = path_from(path);
        if in_conflict {
            self.conflicts.push(path.clone());
        }
        if *mode == b"000000" {
            self.missing.push(path.clone());
        } else if in_conflict || !state.ends_with(b".") {
            self.unstaged.push(path.clone());
        }
        self.uncommitted.push(path);
    }
}

/// Whether one of two paths is the other or a folder around it.
pub(crate) fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
