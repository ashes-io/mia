use mia_domain::{CommitId, Worktree};

use crate::{
    Error, Git,
    changes::Contents,
    git::{Place, commit_id, line},
    landing::Outcome,
};

impl Git {
    /// Puts committed work before somebody who is to judge it. Their own worktree gets all that
    /// is in the target of the work by now, and on top of it one commit with the work, named by
    /// `message`. Returns that commit.
    ///
    /// Whatever they have done there before is thrown away, apart from files that git ignores.
    /// If the work conflicts with its target, this fails with [`Error::Conflicts`], and nothing
    /// has changed.
    pub fn show(
        &self,
        judge: &Worktree,
        work: &Worktree,
        commit: &CommitId,
        message: &str,
    ) -> Result<CommitId, Error> {
        let (_, tip) = self.target_tip(work)?.ok_or(Error::NoTarget)?;
        let contents = Contents::of(&work.repository);
        let tree = match self.outcome(work, &contents, &tip, commit)? {
            Outcome::Contained => format!("{tip}^{{tree}}"),
            Outcome::Merged(tree) => tree,
            Outcome::Conflicts(files) => return Err(Error::Conflicts(files)),
        };
        let place = Place::Worktree(judge);
        let shown = self
            .call(place, "commit-tree")
            .set("user.name", "mia")
            .set("user.email", "mia@localhost")
            .args(["-p", &tip.0, "-F", "-", &tree])
            .input(message)
            .output()?;
        let shown = commit_id(&shown);
        self.show_all(judge, &shown)?;
        Ok(shown)
    }

    /// Puts a commit before somebody who is to judge all that is in it, in the same way.
    pub fn show_all(&self, judge: &Worktree, commit: &CommitId) -> Result<(), Error> {
        let place = Place::Worktree(judge);
        // They may have checked out something else, and no other branch must move.
        let call = self.call(place, "checkout");
        call.args(["--quiet", "--force", "--no-track", "-B", &judge.branch])
            .arg(&commit.0)
            .output()?;
        let call = self.call(place, "clean");
        call.args(["--quiet", "--force", "--force", "-d"])
            .output()
            .map(drop)
    }

    /// All that is on the branch of a mission by now: its last commit, and the files together.
    pub fn whole(&self, mission: &Worktree) -> Result<(CommitId, String), Error> {
        self.ensure_branch(mission)?;
        let Worktree {
            repository, branch, ..
        } = mission;
        let commit = self.tip(repository, branch)?.ok_or(Error::NoTarget)?;
        let call = self.call(Place::Repository(repository), "rev-parse");
        let call = call.args(["--verify", &format!("{commit}^{{tree}}")]);
        let tree = String::from_utf8_lossy(line(&call.output()?)).into_owned();
        Ok((commit, tree))
    }
}
