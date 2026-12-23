use std::path::PathBuf;

use mia_domain::{CommitId, Worktree};

use crate::{
    Changes, Error, Git,
    git::{Place, commit_id, line, path_from, reference},
    status::overlap,
};

/// How the commits of a worktree relate to its target. What is not committed does not count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// There are no commits yet.
    Nothing,
    /// Merging would change nothing: the target has all of it, no matter in which commits.
    /// This is also how the work of a squash merge is found, as long as the target has not
    /// changed the same places since.
    Contained,
    /// It can be merged.
    Clean,
    /// Both sides have changed these files.
    Conflicts(Vec<PathBuf>),
}

/// What would become of the target.
enum Outcome {
    Contained,
    /// The files of both together, as git names them.
    Merged(String),
    Conflicts(Vec<PathBuf>),
}

impl Git {
    /// Commits everything that is in the worktree, as the user and with their hooks.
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
        seen: &Changes,
        message: &str,
    ) -> Result<CommitId, Error> {
        let place = Place::Worktree(worktree);
        let status = self.status(place)?;
        if !status.conflicts.is_empty() {
            return Err(Error::Conflicts(status.conflicts));
        }
        if status.head != seen.snapshot.head {
            return Err(Error::Changed);
        }
        self.stage(worktree, &status, |call| call)?;
        let staged = self.call(place, "write-tree").output()?;
        if line(&staged) != seen.snapshot.tree.as_bytes() {
            return Err(Error::Changed);
        }
        self.call_with_hooks(place, "commit")
            .args(["--quiet", "--cleanup=whitespace", "--file=-"])
            .input(message)
            .output()?;
        self.head(worktree)
    }

    /// Whether the work is in its target, or can get there.
    pub fn standing(&self, worktree: &Worktree) -> Result<Standing, Error> {
        let (_, tip) = self.target_tip(worktree)?.ok_or(Error::NoTarget)?;
        let head = self.head(worktree)?;
        if head == worktree.start {
            return Ok(Standing::Nothing);
        }
        Ok(match self.outcome(worktree, &tip, &head)? {
            Outcome::Contained => Standing::Contained,
            Outcome::Merged(_) => Standing::Clean,
            Outcome::Conflicts(files) => Standing::Conflicts(files),
        })
    }

    /// Merges what is committed into the target and returns the target's last commit. There is a
    /// new commit with this `message` only if the target has moved on.
    ///
    /// Either all of it happens or nothing. [`Error::Conflicts`] names the files both sides have
    /// changed. If the target is checked out somewhere, the files there follow, and git decides
    /// whether changes in that folder allow it: [`Error::InTheWay`] names those that do not.
    /// No hooks run.
    pub fn merge(&self, worktree: &Worktree, message: &str) -> Result<CommitId, Error> {
        let (target, tip) = self.target_tip(worktree)?.ok_or(Error::NoTarget)?;
        let head = self.head(worktree)?;
        let tree = match self.outcome(worktree, &tip, &head)? {
            Outcome::Contained => return Ok(tip),
            Outcome::Merged(tree) => tree,
            Outcome::Conflicts(files) => return Err(Error::Conflicts(files)),
        };
        let merged = if self.contains(worktree, &head, &tip)? {
            head
        } else {
            self.join(worktree, &tree, [&tip, &head], message)?
        };
        self.advance(worktree, target, &tip, &merged)?;
        Ok(merged)
    }

    /// Pushes what is committed to the remote that the target is pushed to, and never
    /// overwrites anything there. Returns the name of the branch. The user's `pre-push` hook
    /// runs, so the same care is due as for [`commit`](Self::commit).
    pub fn push(&self, worktree: &Worktree) -> Result<String, Error> {
        let place = Place::Worktree(worktree);
        let branch = self.branch(place)?.ok_or(Error::NoBranch)?;
        let remote = self.remote(worktree)?;
        self.call_with_hooks(place, "push")
            .args(["--quiet", "--", &remote])
            .arg(format!("HEAD:{}", reference(&branch)))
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
        worktree: &Worktree,
        later: &CommitId,
        commit: &CommitId,
    ) -> Result<bool, Error> {
        let call = self.call(Place::Repository(&worktree.repository), "merge-base");
        let call = call.args(["--is-ancestor", &commit.0, &later.0]);
        Ok(call.answer()?.0)
    }

    /// Tries the merge without touching any branch or file.
    fn outcome(
        &self,
        worktree: &Worktree,
        tip: &CommitId,
        head: &CommitId,
    ) -> Result<Outcome, Error> {
        if self.contains(worktree, tip, head)? {
            return Ok(Outcome::Contained);
        }
        let place = Place::Worktree(worktree);
        let call = self.call(place, "merge-tree").args([
            "--write-tree",
            "-z",
            "--name-only",
            "--no-messages",
            &tip.0,
            &head.0,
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
        let [ours, theirs] = parents;
        let call = self
            .call(place, "commit-tree")
            .args(["-p", &ours.0, "-p", &theirs.0, "-F", "-"])
            .args((line(&signed) == b"true").then_some("-S"))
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
