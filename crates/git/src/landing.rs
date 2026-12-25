use std::path::PathBuf;

use mia_domain::{CommitId, Snapshot, Standing, Worktree};

use crate::{
    Error, Git, Look,
    changes::Contents,
    git::{Place, commit_id, line, path_from, reference},
    status::overlap,
};

/// What would become of the target.
pub(crate) enum Outcome {
    Contained,
    /// The files of both together, as git names them.
    Merged(String),
    Conflicts(Vec<PathBuf>),
}

impl Git {
    /// Commits everything that is in the worktree, as the user and with their hooks, and returns
    /// its last commit. If all is committed already, there is no new one.
    ///
    /// `seen` is what the user agreed to. If anything is different by now, this fails with
    /// [`Error::Changed`]. Files that git left in conflict and nobody has settled fail with
    /// [`Error::Conflicts`]. After a failure everything may be staged.
    ///
    /// Hooks can be files in the worktree that the agent has changed. So only the user's own
    /// word should lead here, in a project they trust.
    pub fn commit(
        &self,
        worktree: &Worktree,
        seen: &Snapshot,
        message: &str,
    ) -> Result<CommitId, Error> {
        let place = Place::Worktree(worktree);
        let status = self.status(place)?;
        if !status.conflicts.is_empty() {
            return Err(Error::Conflicts(status.conflicts));
        }
        if status.head != seen.head {
            return Err(Error::Changed);
        }
        self.stage(worktree, &status, |call| call)?;
        let staged = self.call(place, "write-tree").output()?;
        if line(&staged) != seen.tree.as_bytes() {
            return Err(Error::Changed);
        }
        if !status.uncommitted.is_empty() {
            self.call_with_hooks(place, "commit")
                .args(["--quiet", "--cleanup=whitespace", "--file=-"])
                .input(message)
                .output()?;
        }
        self.head(worktree)
    }

    /// Whether changes are in their target, or can get there. What is not committed counts as if
    /// it were.
    pub fn standing(&self, worktree: &Worktree, look: &Look) -> Result<Standing, Error> {
        let Some((_, tip)) = self.target_tip(worktree)? else {
            return Ok(Standing::NoTarget);
        };
        let Some(head) = &look.snapshot.head else {
            return Ok(Standing::Nothing);
        };
        let work = if look.uncommitted.is_empty() {
            head.clone()
        } else {
            self.commit_aside(look, head)?
        };
        if work == worktree.start {
            return Ok(Standing::Nothing);
        }
        let contents = &look.contents;
        Ok(match self.outcome(worktree, contents, &tip, &work)? {
            Outcome::Contained => Standing::Contained,
            Outcome::Merged(_) => Standing::Clean {
                target_has_moved: !self.contains(contents, &work, &tip)?,
            },
            Outcome::Conflicts(files) => Standing::Conflicts(files),
        })
    }

    /// Makes a commit of all changes that nobody else gets to see.
    fn commit_aside(&self, look: &Look, head: &CommitId) -> Result<CommitId, Error> {
        let call = self
            .call_about(&look.contents, "commit-tree")
            .set("user.name", "mia")
            .set("user.email", "mia@localhost")
            .args(["-p", &head.0, "-m", "All changes", &look.snapshot.tree]);
        Ok(commit_id(&call.output()?))
    }

    /// Commits what is not committed and merges all of it into the target. Returns the target's
    /// last commit. If this leads to conflicts, nothing is committed either.
    ///
    /// The `message` is for the commit, or else for the one that joins both sides. What `seen` is
    /// for and what runs is as for [`commit`](Self::commit) and [`merge`](Self::merge).
    pub fn commit_and_merge(
        &self,
        worktree: &Worktree,
        seen: &Snapshot,
        message: &str,
    ) -> Result<CommitId, Error> {
        let look = self.changes(worktree)?;
        if look.snapshot != *seen {
            return Err(Error::Changed);
        }
        if let Standing::Conflicts(files) = self.standing(worktree, &look)? {
            return Err(Error::Conflicts(files));
        }
        let commit = self.commit(worktree, seen, message)?;
        if look.uncommitted.is_empty() {
            self.merge(worktree, &commit, message)
        } else {
            let message = format!("Merge branch '{}'", worktree.branch);
            self.merge(worktree, &commit, &message)
        }
    }

    /// Merges a commit of the worktree into the target and returns the target's last commit.
    /// There is a new commit with this `message` only if the target has moved on.
    ///
    /// Either all of it happens or nothing. [`Error::Conflicts`] names the files both sides have
    /// changed. If the target is checked out somewhere, the files there follow, and git decides
    /// whether changes in that folder allow it: [`Error::InTheWay`] names those that do not.
    /// No hooks run.
    pub fn merge(
        &self,
        worktree: &Worktree,
        commit: &CommitId,
        message: &str,
    ) -> Result<CommitId, Error> {
        let (target, tip) = self.target_tip(worktree)?.ok_or(Error::NoTarget)?;
        let contents = Contents::of(&worktree.repository);
        let tree = match self.outcome(worktree, &contents, &tip, commit)? {
            Outcome::Contained => return Ok(tip),
            Outcome::Merged(tree) => tree,
            Outcome::Conflicts(files) => return Err(Error::Conflicts(files)),
        };
        let merged = if self.contains(&contents, commit, &tip)? {
            commit.clone()
        } else {
            self.join(worktree, &tree, [&tip, commit], message)?
        };
        // Stopping git between the files and the branch would leave a mess in the user's folder.
        self.uncancelable()
            .advance(worktree, target, &tip, &merged)?;
        Ok(merged)
    }

    /// Pushes a commit of the worktree to the remote that the target is pushed to, and never
    /// overwrites anything there. Returns the name of the branch. The user's `pre-push` hook
    /// runs, so the same care is due as for [`commit`](Self::commit).
    pub fn push(&self, worktree: &Worktree, commit: &CommitId) -> Result<String, Error> {
        let place = Place::Worktree(worktree);
        let branch = self.branch(place)?.ok_or(Error::NoBranch)?;
        let remote = self.remote(worktree)?;
        self.call_with_hooks(place, "push")
            .args(["--quiet", "--", &remote])
            .arg(format!("{commit}:{}", reference(&branch)))
            .output()?;
        Ok(branch)
    }

    /// The commit that is checked out in a worktree.
    pub(crate) fn head(&self, worktree: &Worktree) -> Result<CommitId, Error> {
        let call = self.call(Place::Worktree(worktree), "rev-parse");
        let (born, commit) = call.args(["--verify", "--quiet", "HEAD"]).answer()?;
        born.then(|| commit_id(&commit)).ok_or(Error::NoCommits)
    }

    /// Whether `commit` is part of the history of `later`.
    fn contains(
        &self,
        contents: &Contents,
        later: &CommitId,
        commit: &CommitId,
    ) -> Result<bool, Error> {
        let call = self.call_about(contents, "merge-base");
        let call = call.args(["--is-ancestor", &commit.0, &later.0]);
        Ok(call.answer()?.0)
    }

    /// Tries the merge without touching any branch or file.
    pub(crate) fn outcome(
        &self,
        worktree: &Worktree,
        contents: &Contents,
        tip: &CommitId,
        work: &CommitId,
    ) -> Result<Outcome, Error> {
        if self.contains(contents, tip, work)? {
            return Ok(Outcome::Contained);
        }
        let place = Place::Worktree(worktree);
        let call = contents.see(self.call(place, "merge-tree")).args([
            "--write-tree",
            "-z",
            "--name-only",
            "--no-messages",
            &tip.0,
            &work.0,
        ]);
        let (clean, output) = call.answer()?;
        let mut fields = output.split(|&byte| byte == 0);
        let tree = fields.next().unwrap_or_default();
        if !clean {
            let files = fields.filter(|field| !field.is_empty());
            return Ok(Outcome::Conflicts(files.map(path_from).collect()));
        }
        let call = self.call(place, "rev-parse").arg("--verify");
        let before = call.arg(format!("{tip}^{{tree}}")).output()?;
        Ok(if line(&before) == tree {
            Outcome::Contained
        } else {
            Outcome::Merged(String::from_utf8_lossy(tree).into_owned())
        })
    }

    /// Makes a merge commit that is on no branch yet.
    fn join(
        &self,
        worktree: &Worktree,
        tree: &str,
        parents: [&CommitId; 2],
        message: &str,
    ) -> Result<CommitId, Error> {
        let place = Place::Worktree(worktree);
        let signed = self
            .call(place, "config")
            .args(["--type=bool", "--default=false", "--get", "commit.gpgSign"])
            .output()?;
        let is_signed = self.is_attended && line(&signed) == b"true";
        let [ours, theirs] = parents;
        let call = self
            .call(place, "commit-tree")
            .args(["-p", &ours.0, "-p", &theirs.0, "-F", "-"])
            .args(is_signed.then_some("-S"))
            .arg(tree)
            .input(message);
        Ok(commit_id(&call.output()?))
    }

    /// Moves a branch forward, and with it the files where it is checked out.
    fn advance(
        &self,
        worktree: &Worktree,
        branch: &str,
        from: &CommitId,
        to: &CommitId,
    ) -> Result<(), Error> {
        let mut checkouts = self.checkouts(&worktree.repository)?.into_iter();
        let checkout =
            checkouts.find(|checkout| checkout.branch.as_deref() == Some(branch) && !checkout.gone);
        let Some(checkout) = checkout else {
            let call = self.call(Place::Repository(&worktree.repository), "update-ref");
            let call = call.args(["-m", "mia: merge", &reference(branch), &to.0, &from.0]);
            return call.output().map(drop);
        };
        let place = Place::Folder(&checkout.path);
        let call = self.call(place, "merge").args([
            "--quiet",
            "--ff-only",
            "--no-squash",
            "--no-stat",
            "--no-autostash",
            // Ignored files may be all the user has of something.
            "--no-overwrite-ignore",
            &to.0,
        ]);
        let refused = match call.output() {
            Ok(_) => return Ok(()),
            Err(error @ Error::Failed { .. }) => error,
            Err(error) => return Err(error),
        };

        let call = self.call(Place::Repository(&worktree.repository), "diff-tree");
        let call = call.args(["-r", "-z", "--name-only", "--no-renames", &from.0, &to.0]);
        let changed = call.output()?;
        let changed: Vec<_> = changed
            .split(|&byte| byte == 0)
            .filter(|path| !path.is_empty())
            .map(path_from)
            .collect();
        let status = self.status(place)?;
        let files: Vec<_> = [status.uncommitted, status.repositories, status.ignored]
            .concat()
            .into_iter()
            .filter(|path| changed.iter().any(|changed| overlap(changed, path)))
            .collect();
        Err(if files.is_empty() {
            refused
        } else {
            Error::InTheWay {
                folder: checkout.path,
                files,
            }
        })
    }

    /// Where the target is pushed to by the user's settings, or else the usual remote.
    fn remote(&self, worktree: &Worktree) -> Result<String, Error> {
        let place = Place::Repository(&worktree.repository);
        if let Some(target) = &worktree.target {
            let call = self.call(place, "for-each-ref");
            let call = call.arg("--format=%(push:remotename)");
            let set = call.arg(reference(target)).output()?;
            if !line(&set).is_empty() {
                return Ok(String::from_utf8_lossy(line(&set)).into_owned());
            }
        }
        let remotes = self.call(place, "remote").output()?;
        let remotes = String::from_utf8_lossy(&remotes);
        let remotes: Vec<_> = remotes.lines().collect();
        match remotes[..] {
            [only] => Ok(only.into()),
            _ if remotes.contains(&"origin") => Ok("origin".into()),
            _ => Err(Error::NoRemote),
        }
    }
}
