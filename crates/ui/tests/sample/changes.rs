//! What the worker on the stream decoder has changed.

use mia_domain::*;

use super::ago;

/// The worktree of a worker, and the changes it has left there for the user to decide on.
pub fn leave(worker: &mut Session, extent: Extent) {
    worker.verdict = Some(Verdict::Succeeded);
    worker.worktree = Some(Worktree {
        repository: "/work/shop-web/.git".into(),
        path: "/worktrees/fix".into(),
        folder: "/worktrees/fix".into(),
        branch: "mia/fix".into(),
        start: CommitId("1".into()),
        target: Some("main".into()),
        left_out: 2,
    });
    worker.landing = Some(Landing {
        state: LandingState::Undecided,
        ..Landing::new(extent, ago(5))
    });
}
