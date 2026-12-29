use std::{
    fmt::Display,
    fs, io,
    path::{Path, PathBuf},
};
#[cfg(unix)]
use std::{
    fs::DirBuilder,
    os::unix::{ffi::OsStrExt as _, fs::DirBuilderExt as _},
};

use mia_domain::{CommitId, TrustedFolder, Worktree};

use crate::{
    Checkout, Error, Git, Repository,
    git::{Place, line, private_dir, reference},
};

/// How many characters of a job go into the name of its branch.
const NAME: usize = 40;

/// How the names of mia's branches begin. Git cannot have a branch `mia/…` beside one called
/// `mia`, so there is another way.
const PREFIXES: [&str; 2] = ["mia/", "mia-"];

impl Git {
    /// Chooses the folder, the branch and the first commit for a worker or a mission, and leaves
    /// the repository alone. Keep the answer before [`ensure`](Self::ensure) acts on it: it is all
    /// that is needed to find the work again.
    ///
    /// `id` is that of the worker or the mission, and `job` says in a few words what is to be done.
    /// Both give the branch its name. `root` is where mia keeps all worktrees, away from the
    /// user's repositories.
    ///
    /// The work starts from the last commit of what the user has checked out, without anything
    /// they have not committed.
    pub fn plan(
        &self,
        project: &TrustedFolder,
        id: impl Display,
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

        #[cfg(unix)]
        DirBuilder::new().recursive(true).mode(0o700).create(root)?;
        #[cfg(windows)]
        fs::create_dir_all(root)?;
        let group = group(project, root)?;
        let (path, branch) = self.unused_name(&repository, &group, id, job)?;
        // It can be a repository without files, which has no status.
        let user = self.status(Place::Folder(project.path()));
        Ok(Worktree {
            folder: self.folder_in(&path, &repository, &start, &inside)?,
            repository,
            path,
            branch,
            start,
            target,
            left_out: user.map_or(0, |user| user.uncommitted.len()),
        })
    }

    /// Chooses the same for a member of a mission. Its work starts from all that is on the branch
    /// of the mission by now, and has that branch as its target.
    pub fn plan_member(
        &self,
        mission: &Worktree,
        id: impl Display,
        job: &str,
    ) -> Result<Worktree, Error> {
        let Worktree {
            repository, branch, ..
        } = mission;
        let start = self.tip(repository, branch)?.ok_or(Error::NoTarget)?;
        let target = Some(branch.clone());
        let group = mission.path.parent().unwrap_or(&mission.path);
        let (path, branch) = self.unused_name(repository, group, id, job)?;
        let inside = mission
            .folder
            .strip_prefix(&mission.path)
            .unwrap_or("".as_ref());
        Ok(Worktree {
            folder: self.folder_in(&path, repository, &start, inside)?,
            repository: repository.clone(),
            path,
            branch,
            start,
            target,
            left_out: 0,
        })
    }

    /// A folder in `group` and a branch that nobody has yet.
    fn unused_name(
        &self,
        repository: &Path,
        group: &Path,
        id: impl Display,
        job: &str,
    ) -> Result<(PathBuf, String), Error> {
        let [usual, other] = PREFIXES;
        let prefix = match self.tip(repository, "mia")? {
            None => usual,
            Some(_) => other,
        };
        let id = id.to_string().replace('-', "");
        let (mut path, mut branch) = Default::default();
        // The end of an id is its most random part. The whole of it is unique.
        for length in [6, id.len()] {
            let name = format!("{}-{}", name_for(job), &id[id.len() - length..]);
            path = group.join(&name);
            branch = format!("{prefix}{name}");
            let taken = path.exists()
                || repository.join("worktrees").join(&name).exists()
                || self.tip(repository, &branch)?.is_some();
            if !taken {
                break;
            }
        }
        Ok((path, branch))
    }

    /// Where the project's folder is in the worktree at `path`, or all of that if `commit` does
    /// not have it.
    fn folder_in(
        &self,
        path: &Path,
        repository: &Path,
        commit: &CommitId,
        inside: &Path,
    ) -> Result<PathBuf, Error> {
        let mut folder = path.to_owned();
        if self.is_folder_in(repository, commit, inside)? {
            folder.extend(inside);
        }
        Ok(folder)
    }

    /// The worktrees that mia has made for a project below `root`, whoever they were for, as far
    /// as [`loss`](Self::loss) and [`remove`](Self::remove) need to know them.
    pub fn worktrees(&self, project: &TrustedFolder, root: &Path) -> Result<Vec<Worktree>, Error> {
        let Repository {
            path: repository,
            commit,
            ..
        } = self.repository(project.path())?;
        let (Some(start), Ok(group)) = (commit, group(project, root)) else {
            return Ok(Vec::new());
        };
        let mut worktrees = Vec::new();
        for Checkout { path, .. } in self.checkouts(&repository)? {
            // The agent may have checked out another branch, so the name tells which one is mia's.
            let name = path.strip_prefix(&group).ok().and_then(Path::to_str);
            let Some(name) = name.filter(|name| !name.is_empty()) else {
                continue;
            };
            let [mut branch, other] = PREFIXES.map(|prefix| format!("{prefix}{name}"));
            if self.tip(&repository, &branch)?.is_none() {
                branch = other;
            }
            worktrees.push(Worktree {
                repository: repository.clone(),
                folder: path.clone(),
                path,
                branch,
                start: start.clone(),
                target: None,
                left_out: 0,
            });
        }
        Ok(worktrees)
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
        #[cfg(unix)]
        let name = [commit.0.as_bytes(), b":", folder.as_os_str().as_bytes()].concat();
        #[cfg(windows)]
        let name = [
            commit.0.as_bytes(),
            b":",
            folder.to_string_lossy().replace('\\', "/").as_bytes(),
        ]
        .concat();
        let kind = call
            .arg("--batch-check=%(objecttype)")
            .input(name)
            .output()?;
        Ok(line(&kind) == b"tree")
    }

    /// Sees to it that the branch is there, without a folder for it. A mission needs no more until
    /// somebody looks at its work.
    pub fn ensure_branch(&self, worktree: &Worktree) -> Result<(), Error> {
        let Worktree {
            repository, branch, ..
        } = worktree;
        if self.tip(repository, branch)?.is_some() {
            return Ok(());
        }
        let call = self.call(Place::Repository(repository), "update-ref");
        // Without an old commit, git refuses if the branch has come into being meanwhile.
        let made = call
            .args([&reference(branch), &worktree.start.0, ""])
            .output();
        match made {
            Err(_) if self.tip(repository, branch)?.is_some() => Ok(()),
            made => made.map(drop),
        }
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

/// Where the worktrees of a project are, inside the folder for all of them.
fn group(project: &TrustedFolder, root: &Path) -> io::Result<PathBuf> {
    let name = project.path().file_name().unwrap_or("project".as_ref());
    Ok(root.canonicalize()?.join(name))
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
