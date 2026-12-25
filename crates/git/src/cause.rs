//! What is behind a failure, for those who can mend it. Git only tells it in its own words.

use std::{
    io::{ErrorKind, Write as _},
    path::Path,
};

use mia_domain::{TrustedFolder, Worktree};

use crate::{
    Error, Git,
    git::{Place, private_dir, reference},
};

/// A disk with less room than this is as good as full.
const ROOM: usize = 16 << 20;

impl Git {
    /// Fails with [`Error::NoAuthor`] if git does not know in whose name to commit. Without that,
    /// nothing can come of any work.
    pub fn require_author(&self, project: &TrustedFolder) -> Result<(), Error> {
        self.author(Place::Folder(project.path()))
    }

    fn author(&self, place: Place) -> Result<(), Error> {
        let is_known = |who| self.call(place, "var").arg(who).output().is_ok();
        if ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"]
            .iter()
            .all(is_known)
        {
            return Ok(());
        }
        // Where git can do nothing at all, it is not for want of an author.
        self.branch(place)?;
        Err(Error::NoAuthor)
    }

    /// Finds out what is behind the failure of something that was done in a worktree. An error
    /// that says so itself, or behind which there is nothing to be found, stays as it is.
    pub fn cause(&self, worktree: &Worktree, error: Error) -> Error {
        let repository = &worktree.repository;
        let private = private_dir(worktree);
        let branches = [Some(&worktree.branch), worktree.target.as_ref()];
        let mut locks = branches.into_iter().flatten().map(|branch| {
            let lock = format!("{}.lock", reference(branch));
            repository.join(lock)
        });
        match error {
            Error::Io(error) if is_for_want_of_room(error.kind()) => Error::DiskFull,
            Error::Failed { .. } | Error::Unfit(_) | Error::NoFolder(_) | Error::Io(_) => {
                if !repository.exists() {
                    Error::NotARepository
                } else if [repository, &worktree.path]
                    .into_iter()
                    .any(|it| is_full(it))
                {
                    Error::DiskFull
                } else if let Some(lock) = locks.find(|lock| lock.exists()) {
                    Error::Locked(lock)
                } else if ["index.lock", "HEAD.lock"]
                    .iter()
                    .any(|it| private.join(it).exists())
                {
                    Error::Unfit(error.to_string())
                } else if let Err(Error::NoAuthor) = self.author(Place::Worktree(worktree)) {
                    Error::NoAuthor
                } else {
                    error
                }
            }
            error => error,
        }
    }
}

/// Whether the disk has no room for more in a folder, which may be gone.
fn is_full(folder: &Path) -> bool {
    let folder = folder.ancestors().find(|folder| folder.exists());
    let file = tempfile::tempfile_in(folder.unwrap_or(Path::new("/")));
    let written = file.and_then(|mut file| file.write_all(&vec![0; ROOM]));
    written.is_err_and(|error| is_for_want_of_room(error.kind()))
}

fn is_for_want_of_room(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::StorageFull | ErrorKind::QuotaExceeded)
}
