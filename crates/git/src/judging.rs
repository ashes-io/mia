use mia_domain::{CommitId, Worktree};

use crate::{
    Error, Git,
    changes::Contents,
    git::{Place, commit_id},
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
        // They may have checked out something else, and no other branch must move.
        let call = self.call(place, "checkout");
        call.args(["--quiet", "--force", "--no-track", "-B", &judge.branch])
            .arg(&shown.0)
            .output()?;
        let call = self.call(place, "clean");
        call.args(["--quiet", "--force", "--force", "-d"])
            .output()?;
        Ok(shown)
    }
}
