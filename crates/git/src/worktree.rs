use std::{
    fs::{self, DirBuilder},
    os::unix::{ffi::OsStrExt as _, fs::DirBuilderExt as _},
    path::Path,
};

use mia_domain::{CommitId, SessionId, TrustedFolder, Worktree};

use crate::{
    Error, Git, Repository,
    git::{Place, line, private_dir, reference},
};

/// How many characters of a job go into the name of its branch.
const NAME: usize = 40;

impl Git {
    /// Chooses the folder, the branch and the first commit for a worker, and leaves the
    /// repository alone. Keep the answer before [`ensure`](Self::ensure) acts on it: it is all
    /// that is needed to find the work again.
    ///
    /// `job` says in a few words what the worker is to do and gives the branch its name.
    /// `root` is where mia keeps all worktrees, away from the user's repositories.
    ///
    /// The work starts from the last commit of what the user has checked out, without anything
    /// they have not committed.
    pub fn plan(
        &self,
        project: &TrustedFolder,
        session: SessionId,
        job: &str,
        root: &Path,
    ) -> Result<Worktree, Error> {
        let Repository {
            path: repository,
            inside,
            commit,
            branch: target,
        } = self.repository(project.path())?;
        let start = commit.ok_or(Error::NoCommits)?;

        DirBuilder::new().recursive(true).mode(0o700).create(root)?;
        let name = project.path().file_name().unwrap_or("project".as_ref());
        let group = root.canonicalize()?.join(name);

        // Git cannot have a branch `mia/…` beside one called `mia`.
        let prefix = match self.tip(&repository, "mia")? {
            None => "mia/",
            Some(_) => "mia-",
        };
        let id = session.to_string().replace('-', "");
        let (mut path, mut branch) = Default::default();
        // The end of an id is its most random part. The whole of it is unique.
        for length in [6, id.len()] {
            let name = format!("{}-{}", name_for(job), &id[id.len() - length..]);
            path = group.join(&name);
            branch = format!("{prefix}{name}");
            let taken = path.exists()
                || repository.join("worktrees").join(&name).exists()
                || self.tip(&repository, &branch)?.is_some();
            if !taken {
                break;
            }
        }

        let mut folder = path.clone();
        if self.is_folder_in(&repository, &start, &inside)? {
            folder.extend(&inside);
        }
        // It can be a repository without files, which has no status.
        let user = self.status(Place::Folder(project.path()));
        Ok(Worktree {
            repository,
            path,
            folder,
            branch,
            start,
            target,
            left_out: user.map_or(0, |user| user.uncommitted.len()),
        })
    }

    /// Whether `folder` is an ordinary folder in the files of `commit`. It may be missing
    /// there, or be a link to anywhere.
    fn is_folder_in(
        &self,
        repository: &Path,
        commit: &CommitId,
        folder: &Path,
    ) -> Result<bool, Error> {
        let call = self.call(Place::Repository(repository), "cat-file");
        let name = [commit.0.as_bytes(), b":", folder.as_os_str().as_bytes()].concat();
        let kind = call
            .arg("--batch-check=%(objecttype)")
            .input(name)
            .output()?;
        Ok(line(&kind) == b"tree")
    }

    /// Sees to it that the worktree is there. A new one gets its branch and its folder; one
    /// whose folder was deleted gets back what was committed. If all is there, nothing happens.
    ///
    /// Submodules stay empty, as git leaves them. If this fails or is canceled, what it began is
    /// removed again.
    pub fn ensure(&self, worktree: &Worktree) -> Result<(), Error> {
        let private = private_dir(worktree);
        if worktree.path.exists() && private.exists() {
            return Ok(());
        }
        self.forget(worktree)?;
        let begun = !worktree.path.exists();
        let known = self.tip(&worktree.repository, &worktree.branch)?.is_some();
        let call = self
            .call(Place::Repository(&worktree.repository), "worktree")
            .args(["add", "--quiet"]);
        let call = if known {
            call.arg(&worktree.path).arg(&worktree.branch)
        } else {
            call.args(["--no-track", "-b", &worktree.branch])
                .arg(&worktree.path)
                .arg(&worktree.start.0)
        };
        let added = call.output();
        if added.is_err() && begun {
            let git = self.uncancelable();
            let _ = fs::remove_dir_all(&worktree.path);
            let _ = git.forget(worktree);
            if !known {
                let call = git.call(Place::Repository(&worktree.repository), "update-ref");
                let _ = call
                    .args(["-d", &reference(&worktree.branch), &worktree.start.0])
                    .output();
            }
        }
        added.map(drop)
    }

    /// Takes a worktree whose folder is gone off git's list.
    pub(crate) fn forget(&self, worktree: &Worktree) -> Result<(), Error> {
        if !private_dir(worktree).exists() {
            return Ok(());
        }
        let call = self.call(Place::Repository(&worktree.repository), "worktree");
        call.args(["remove", "--force", "--force"])
            .arg(&worktree.path)
            .output()
            .map(drop)
    }
}

/// Turns a job into a part of a branch name: letters and digits of any script, and hyphens.
fn name_for(job: &str) -> String {
    let mut name = String::new();
    for character in job.chars().take(NAME) {
        if character.is_alphanumeric() {
            name.extend(character.to_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    match name.trim_end_matches('-') {
        "" => "job".into(),
        name => name.into(),
    }
}
