//! Worktrees of which no session is left. What loses nothing goes by itself, and the user decides
//! about the rest.

use std::sync::Arc;

use mia_domain::{Cancel, Leftover, Loss, Project, ProjectId, Refused, Worktree};
use mia_git::Git;

use crate::core::{Core, new_id};

impl Core {
    pub fn look_for_leftovers(&mut self) {
        let projects = self.ledger.workbench().projects.iter();
        for project in projects.map(|project| project.id).collect::<Vec<_>>() {
            self.look_for_leftovers_of(project);
        }
    }

    /// Looks for them in a project, if the user trusts it: git runs what is set up there.
    pub fn look_for_leftovers_of(&mut self, project: ProjectId) {
        let known = self.ledger.workbench().project(project);
        let Some(folder) = known.and_then(Project::folder) else {
            return;
        };
        let root = self.worktrees.clone();
        self.tidy(
            move |git| git.worktrees(&folder, &root).unwrap_or_default(),
            move |core, mut found| {
                found.retain(|worktree| !core.is_in_use(worktree));
                core.tidy(
                    move |git| {
                        found
                            .into_iter()
                            .filter_map(|it| left_in(git, it))
                            .collect()
                    },
                    move |core, left: Vec<_>| {
                        let known = core.ledger.workbench().project(project);
                        let is_news = known.is_some_and(|it| it.trusted && it.leftovers != left);
                        if is_news && let Some(project) = core.ledger.edit::<Project>(project) {
                            project.leftovers = left;
                        }
                    },
                );
            },
        );
    }

    /// Removes one, now that the user knows what is lost with it.
    pub fn clear_leftover(
        &mut self,
        id: ProjectId,
        leftover: Arc<Leftover>,
    ) -> Result<(), Refused> {
        let project: &mut Project = self.ledger.edit(id).ok_or(Refused::Gone)?;
        let mut known = project.leftovers.iter();
        let place = known.position(|it| it.worktree == leftover.worktree);
        project.leftovers.remove(place.ok_or(Refused::Gone)?);
        self.tidy(
            move |git| drop(git.remove(&leftover.worktree, &leftover.loss)),
            // It is back if there was more to lose than the user knew.
            move |core, ()| core.look_for_leftovers_of(id),
        );
        Ok(())
    }

    fn is_in_use(&self, worktree: &Worktree) -> bool {
        let workbench = self.ledger.workbench();
        let sessions = workbench.sessions.iter();
        let of_sessions = sessions.filter_map(|session| session.worktree.as_ref());
        let of_missions = workbench.missions.iter().map(|mission| &mission.worktree);
        let of_programs = self.programs.values().filter_map(|it| it.orphan.as_ref());
        let mut used = of_sessions.chain(of_missions).chain(of_programs);
        used.any(|it| it.path == worktree.path)
    }

    /// Does something about worktrees that belong to nobody. mia does not quit in the middle.
    fn tidy<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Git) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        if self.quitting {
            return;
        }
        let (id, cancel) = (new_id(), Cancel::new());
        let git = self.git(cancel.clone());
        self.deeds.insert(id, cancel);
        self.in_background(
            move || work(&git),
            move |core, outcome| {
                core.deeds.remove(&id);
                then(core, outcome);
            },
        );
    }
}

/// Removes a worktree unless something is lost with it.
fn left_in(git: &Git, worktree: Worktree) -> Option<Arc<Leftover>> {
    let loss = git.loss(&worktree).ok()?;
    if loss.is_empty() {
        let _ = git.remove(&worktree, &Loss::default());
        return None;
    }
    Some(Arc::new(Leftover { worktree, loss }))
}
