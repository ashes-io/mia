use std::{fs, io, path::PathBuf};

use mia_domain::{CommitId, Worktree};

use crate::{
    Error, Git,
    git::{Place, path_from},
};

/// What exists only in a worktree, and is gone once that is removed.
#[derive(Clone, Debug, Default)]
pub struct Loss {
    /// Files whose changes are in no commit.
    pub files: Vec<PathBuf>,
    /// Commits that are on no other branch, on no tag, and on no remote as far as is known.
    /// The newest comes first.
    pub commits: Vec<Commit>,
    /// Folders with a repository of their own: submodules and what the agent has cloned or
    /// begun. Mia does not look into them, so it cannot say whether anything in them is new.
    pub repositories: Vec<PathBuf>,
    /// Files, and whole folders where possible, that git was told to ignore: mostly what
    /// builds leave behind.
    pub ignored: Vec<PathBuf>,
    /// The content of all files, as git names it.
    tree: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: CommitId,
    /// The first line of its message.
    pub subject: String,
}

impl Loss {
    /// Whether nothing is lost but ignored files.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.commits.is_empty() && self.repositories.is_empty()
    }

    /// Whether whoever agreed to `self` knew about everything in `now`.
    fn covers(&self, now: &Self) -> bool {
        now.is_empty()
            || self.tree == now.tree
                && self.commits == now.commits
                && self.repositories == now.repositories
    }
}

impl Git {
    /// Finds out what [`remove`](Self::remove) would destroy.
    pub fn loss(&self, worktree: &Worktree) -> Result<Loss, Error> {
        let mut loss = Loss::default();
        let mut tips = Vec::new();
        if worktree.path.exists() {
            let status = self.status(Place::Worktree(worktree))?;
            loss.tree = Some(self.snapshot(worktree, &status)?.tree);
            loss.repositories = self.submodules(worktree)?;
            loss.repositories.extend(status.repositories);
            if worktree.path.join(".git").is_dir() {
                loss.repositories.push(".".into());
            }
            loss.files = status.uncommitted;
            loss.ignored = status.ignored;
            tips.extend(status.head);
        }

        let place = Place::Repository(&worktree.repository);
        let mut call = self.call(place, "rev-list");
        call = call.args(["--format=%s", "--encoding=UTF-8"]);
        if !self.is_elsewhere(worktree)? {
            tips.extend(self.tip(&worktree.repository, &worktree.branch)?);
            call = call.args(["--exclude", &worktree.branch]);
        }
        if !tips.is_empty() {
            let call = call
                .arg("--not")
                .args(["--branches", "--tags", "--remotes", "--not"])
                .args(tips.iter().map(|tip| &tip.0));
            let commits = call.output()?;
            let commits = String::from_utf8_lossy(&commits);
            let mut lines = commits.lines();
            while let (Some(id), Some(subject)) = (lines.next(), lines.next()) {
                loss.commits.push(Commit {
                    id: CommitId(id.trim_start_matches("commit ").into()),
                    subject: subject.into(),
                });
            }
        }
        Ok(loss)
    }

    /// Removes a worktree with its folder and its branch. The agent has to have ended.
    ///
    /// `accepted` is what the user agreed to lose, from [`loss`](Self::loss). If by now there is
    /// anything else to lose, this fails with [`Error::Changed`] and removes nothing. So with
    /// `Loss::default()` it removes only what can be removed without asking anyone.
    pub fn remove(&self, worktree: &Worktree, accepted: &Loss) -> Result<(), Error> {
        if !accepted.covers(&self.loss(worktree)?) {
            return Err(Error::Changed);
        }
        // From here on, stopping halfway would help nobody.
        let git = self.uncancelable();
        // Git itself would refuse a folder whose `.git` the agent has changed.
        match fs::remove_dir_all(&worktree.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        git.forget(worktree)?;
        if !git.is_elsewhere(worktree)?
            && git.tip(&worktree.repository, &worktree.branch)?.is_some()
        {
            let call = git.call(Place::Repository(&worktree.repository), "branch");
            call.args(["-D", "--quiet", &worktree.branch]).output()?;
        }
        Ok(())
    }

    /// Whether the branch is checked out in another folder, so that it has to stay.
    fn is_elsewhere(&self, worktree: &Worktree) -> Result<bool, Error> {
        let checkouts = self.checkouts(&worktree.repository)?;
        Ok(checkouts.iter().any(|checkout| {
            checkout.branch.as_ref() == Some(&worktree.branch) && checkout.path != worktree.path
        }))
    }

    /// The submodules that are not just empty folders.
    fn submodules(&self, worktree: &Worktree) -> Result<Vec<PathBuf>, Error> {
        let call = self.call(Place::Worktree(worktree), "ls-files");
        let files = call.args(["--stage", "-z"]).output()?;
        let paths = files.split(|&byte| byte == 0).filter_map(|file| {
            // `mode name stage`, a tab and the path.
            let path = file.splitn(2, |&byte| byte == b'\t').nth(1)?;
            file.starts_with(b"160000 ").then(|| path_from(path))
        });
        let filled = |path: &PathBuf| worktree.path.join(path).join(".git").exists();
        Ok(paths.filter(filled).collect())
    }
}
