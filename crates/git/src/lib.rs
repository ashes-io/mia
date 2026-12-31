//! What mia does with git and GitHub: a worktree for each worker, a branch for each mission, what
//! has changed there, and how that gets to where it belongs. It runs the user's own `git` and
//! `gh`, which know who the user is, how they sign and where they are signed in.
//!
//! [`Git::plan`] chooses a [`Worktree`](mia_domain::Worktree), a plain record that mia stores.
//! Everything else takes this record, so there is nothing to open again after a restart.
//!
//! Every function returns when its programs have ended. Those that touch many files, sign or
//! use the network can take long: call them on a thread, and stop them with a
//! [`Cancel`](mia_domain::Cancel).
//!
//! # Trust
//!
//! A repository can name programs for git to run, and mia runs git when nobody is watching. So
//! almost everything that git would run is switched off, and what is left depends on the user's
//! trust in the project:
//!
//! | | Runs from the repository or its configuration |
//! | --- | --- |
//! | [`Git::repository`], [`Git::checkouts`], [`GitHub::pull_request`], [`GitHub::events`] | nothing: safe before the user trusts the project |
//! | [`Git::files`], [`Git::files_of`], [`Git::plan_member`], [`Git::ensure_branch`], [`Git::require_author`], [`Git::cause`] | nothing |
//! | [`Git::ensure`], [`Git::bring_ignored`], [`Git::changes`], [`Git::uncommitted`], [`Git::compare`], [`Git::standing`], [`Git::show`], [`Git::loss`], [`Git::remove`] | filters, merge drivers, and what fetches missing files of a partial clone |
//! | [`Git::merge`] | the same, and the program that signs |
//! | [`Git::commit`], [`Git::commit_and_merge`] | the same, the program that signs, and all hooks |
//! | [`Git::push`], [`GitHub::open`] | the same, all hooks, and what connects to the remote |
//!
//! Which repository on GitHub is meant is up to the project's configuration, so
//! [`GitHub::events`] takes only a trusted project all the same.
//!
//! What mia does while the user is not there, such as joining the work of a mission, it does with
//! [`Git::unattended`]. That runs no hooks and signs nothing, also when it commits.
//!
//! There is a worktree only for a [`TrustedFolder`](mia_domain::TrustedFolder), because
//! [`Git::plan`] takes nothing else.
//!
//! Filters stay on because files would be wrong without them: with Git LFS or git-crypt, a
//! commit would hold the bare file instead of its reference or its secret form. Hooks run where
//! the user has put them to check their work, and nowhere else. Merging runs none.
//!
//! An agent can write to its worktree. Mia therefore tells git where the repository is instead
//! of believing the worktree's `.git`, follows no link, and does not look into repositories
//! inside the worktree.
//!
//! # Words
//!
//! Answers come from exit codes and from formats that git and `gh` keep stable for programs.
//! What they say to people is only passed on, in [`Error::Failed`]. [`Git::cause`] looks for itself
//! what may be behind that.

mod cause;
mod changes;
mod diff;
mod error;
mod events;
mod files;
mod git;
mod github;
mod judging;
mod landing;
mod loss;
mod program;
mod status;
mod worktree;

pub use changes::Look;
pub use error::Error;
pub use events::News;
pub use git::{Checkout, Git, Repository};
pub use github::GitHub;
