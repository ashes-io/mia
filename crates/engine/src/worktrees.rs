//! Custody, change observation and cleanup of worktrees: exclusive background deeds on one or two
//! sessions, periodic and reactive looks at changes, retirement of spare or orphaned worktrees,
//! and project leftover scans.

use std::{
    collections::HashMap,
    mem,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

/// Serializes target-branch merges per repository so two concurrent workers or missions closing at
/// the same instant on the same repository never race on target ref advancement.
pub fn repo_merge_lock(repository: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let mut map = LOCKS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.entry(repository.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    Cancel, ChangedFile, Hurdle, Leftover, Loss, Mission, MissionId, Obstacle, Project, ProjectId,
    Refused, Review, SessionId, Standing, TrustedFolder, Worktree,
};
use mia_git::{Error, Git, Look};
use mia_news::Feed;

use crate::{core::Core, launch::Sender, workers::worker_named_for};

/// How long after a look the next one begins if the worker has done something, if somebody
/// follows the changes, and if nobody follows them while a landing is still open: others can
/// change files and branches, too. After a long look all of them are longer.
const SOON: SignedDuration = SignedDuration::from_secs(1);
const LATER: SignedDuration = SignedDuration::from_secs(5);
const UNSEEN: SignedDuration = SignedDuration::from_secs(15);

/// How long something waits for the last turn of a worker to end. It has reported in it, and says
/// a few more words at most.
const LAST_WORDS: SignedDuration = SignedDuration::from_secs(30);

/// All worktree custody, change watching, orphan retirement and project leftover errands.
#[derive(Default)]
pub struct Worktrees {
    root: PathBuf,
    watched: HashMap<SessionId, Watched>,
    /// Sessions whose worktrees are currently being changed, staged or removed.
    deeds: HashMap<SessionId, Cancel>,
    /// Worktrees of deleted sessions waiting until their running program or deed is over.
    orphans: HashMap<SessionId, Worktree>,
    /// Background leftover scans and removals, tracked by project rather than fake session ids.
    project_tidies: Vec<(ProjectId, u64, Cancel)>,
    next_tidy: u64,
    /// Missions whose branch is being checked or closed.
    closing: HashMap<MissionId, Cancel>,
    /// What is to be done with a worker's worktree as soon as the worker is at rest.
    waiting: Vec<Waiting>,
}

/// Where the changes of a session are.
enum Ground {
    Worktree(Worktree),
    /// In the project's own folder, among those of the user and of everybody else there.
    Project(TrustedFolder),
}

struct Waiting {
    worker: SessionId,
    /// Then it is done in any case, and says itself why it cannot be.
    until: Timestamp,
    deed: Box<dyn FnOnce(&mut Core) + Send>,
}

#[derive(Default)]
struct Watched {
    feeds: Vec<Feed<Result<Review, Refused>>>,
    /// Tells the look that is under way from one that nobody waits for any more.
    number: u32,
    under_way: Option<Cancel>,
    /// The worker has done something since the last look began.
    is_stale: bool,
    /// Nobody works in the worktree any more. If there is nothing in it, it goes.
    is_spare: bool,
    /// When the last look has ended, and how long it took.
    last: Option<(Timestamp, SignedDuration)>,
    look: Option<Look>,
    review: Option<Result<Review, Refused>>,
}

impl Watched {
    /// When to look again. `None` while held, under way, or unneeded.
    fn due(&self, is_held: bool, awaits_landing: bool) -> Option<Timestamp> {
        let (end, took) = match self.last {
            _ if is_held || self.under_way.is_some() => return None,
            None => return Some(Timestamp::MIN),
            Some(last) => last,
        };
        if self.is_spare {
            Some(Timestamp::MIN)
        } else if self.is_stale {
            Some(end + SOON.max(took * 3))
        } else if !self.feeds.is_empty() {
            Some(end + LATER.max(took * 10))
        } else if awaits_landing {
            Some(end + UNSEEN.max(took * 20))
        } else {
            None
        }
    }
}

impl Worktrees {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            ..Self::default()
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether no look, worktree deed, mission closing or project leftover scan runs.
    pub fn is_idle(&self) -> bool {
        self.watched
            .values()
            .all(|watched| watched.under_way.is_none())
            && self.deeds.is_empty()
            && self.project_tidies.is_empty()
            && self.closing.is_empty()
    }

    pub fn cancel(&self) {
        self.watched
            .values()
            .filter_map(|it| it.under_way.as_ref())
            .for_each(Cancel::cancel);
        self.deeds.values().for_each(Cancel::cancel);
        self.project_tidies
            .iter()
            .for_each(|(.., cancel)| cancel.cancel());
        self.closing.values().for_each(Cancel::cancel);
    }

    pub fn next_patience(&self) -> Option<Timestamp> {
        self.waiting.iter().map(|it| it.until).min()
    }

    pub fn is_busy(&self, session: SessionId) -> bool {
        self.deeds.contains_key(&session)
    }

    pub fn is_busy_in(&self, mission: &Mission) -> bool {
        self.closing.contains_key(&mission.id)
            || self.deeds.keys().any(|id| mission.member(*id).is_some())
    }

    pub fn is_closing(&self, mission: MissionId) -> bool {
        self.closing.contains_key(&mission)
    }

    pub fn is_followed(&self, worker: SessionId) -> bool {
        self.watched.contains_key(&worker)
    }

    /// The worker has done something, so its changes may be others now.
    pub fn touch(&mut self, worker: SessionId) {
        if let Some(watched) = self.watched.get_mut(&worker) {
            watched.is_stale = true;
        }
    }

    /// Nobody works in the worktree of this worker any more.
    pub fn spare(&mut self, worker: SessionId) {
        self.watched.entry(worker).or_default().is_spare = true;
    }

    pub(crate) fn hold(&mut self, worker: SessionId, cancel: Cancel) {
        if let Some(watched) = self.watched.get_mut(&worker) {
            watched.number += 1;
            if let Some(look) = watched.under_way.take() {
                look.cancel();
            }
        }
        self.deeds.insert(worker, cancel);
    }

    pub(crate) fn release(&mut self, worker: SessionId) {
        self.deeds.remove(&worker);
    }
}

impl Core {
    /// Runs a background `Git` deed while holding exclusive custody of 1 or 2 sessions' worktree
    /// slots, canceling any conflicting `Look` and settling spare or orphaned worktrees afterwards.
    pub fn run_deed<const N: usize, T: Send + 'static>(
        &mut self,
        sessions: [SessionId; N],
        attended: bool,
        work: impl FnOnce(&Git) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        let cancel = Cancel::new();
        let git = self.git(cancel.clone());
        let git = if attended { git } else { git.unattended() };
        for session in sessions {
            self.worktrees.hold(session, cancel.clone());
        }
        self.in_background(
            move || work(&git),
            move |core, outcome| {
                for session in sessions {
                    core.worktrees.release(session);
                }
                core.stirred = true;
                then(core, outcome);
                for session in sessions {
                    core.after_worktree_released(session);
                }
            },
        );
    }

    /// Runs background `Git` inspection of a mission's branch while marking the mission as closing.
    pub fn run_mission_close<T: Send + 'static>(
        &mut self,
        mission: MissionId,
        work: impl FnOnce(&Git) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        let cancel = Cancel::new();
        let git = self.git(cancel.clone());
        self.worktrees.closing.insert(mission, cancel);
        self.in_background(
            move || work(&git),
            move |core, outcome| {
                core.worktrees.closing.remove(&mission);
                core.stirred = true;
                then(core, outcome);
            },
        );
    }

    /// Runs a background project leftover scan or removal tracked under `project`.
    pub fn run_project_tidy<T: Send + 'static>(
        &mut self,
        project: ProjectId,
        work: impl FnOnce(&Git) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        if self.quitting {
            return;
        }
        self.worktrees.next_tidy += 1;
        let (ticket, cancel) = (self.worktrees.next_tidy, Cancel::new());
        let git = self.git(cancel.clone());
        self.worktrees
            .project_tidies
            .push((project, ticket, cancel));
        self.in_background(
            move || work(&git),
            move |core, outcome| {
                core.worktrees
                    .project_tidies
                    .retain(|(_, id, _)| *id != ticket);
                then(core, outcome);
            },
        );
    }

    pub(crate) fn after_worktree_released(&mut self, id: SessionId) {
        if self.settle_orphan(id) || self.quitting || self.worktrees.is_busy(id) {
            return;
        }
        let needs_look = self
            .worktrees
            .watched
            .get(&id)
            .is_some_and(|w| w.is_spare && w.under_way.is_none());
        if needs_look {
            self.look(id);
        }
    }

    /// Records or retires the worktree of a session that is being deleted.
    pub fn retire_deleted_worktree(&mut self, id: SessionId, worktree: Worktree) {
        if self.programs.contains_key(&id) || self.worktrees.is_busy(id) {
            self.worktrees.orphans.insert(id, worktree);
        } else {
            self.clear_away(id, worktree, |_| Ok(Loss::default()));
        }
    }

    /// Clears away the orphaned worktree of a deleted session once neither its program nor any
    /// deed holds it. Returns `true` if an orphan was handled or is still waiting.
    pub fn settle_orphan(&mut self, id: SessionId) -> bool {
        if !self.worktrees.orphans.contains_key(&id) {
            return false;
        }
        if self.programs.contains_key(&id) || self.worktrees.is_busy(id) {
            return true;
        }
        if let Some(worktree) = self.worktrees.orphans.remove(&id)
            && !self.quitting
        {
            self.clear_away(id, worktree, |_| Ok(Loss::default()));
        }
        true
    }

    /// The worktree of a worker whose job is over, if nobody is at work in it.
    pub fn free_worktree(&self, worker: SessionId) -> Result<Worktree, Refused> {
        let worktree = self.worktree_of(worker)?;
        match self.is_at_rest(worker) {
            true => Ok(worktree),
            false => Err(Refused::AtWork),
        }
    }

    /// Does something with a worker that has reported, once the turn is over in which it did.
    pub fn once_at_rest(
        &mut self,
        caller: SessionId,
        name: String,
        deed: impl FnOnce(&mut Self, String) + Send + 'static,
    ) {
        let worker = worker_named_for(self.ledger.workbench(), caller, &name).ok();
        match worker.filter(|it| !it.has_open_job() && !self.is_at_rest(it.id)) {
            Some(worker) => self.worktrees.waiting.push(Waiting {
                worker: worker.id,
                until: self.now() + LAST_WORDS,
                deed: Box::new(move |core| deed(core, name)),
            }),
            None => deed(self, name),
        }
    }

    /// Does what has waited for workers that are at rest by now, or has waited long enough.
    pub fn do_what_waited(&mut self) {
        let now = self.now();
        let waiting = mem::take(&mut self.worktrees.waiting);
        for it in waiting {
            if it.until <= now || self.is_at_rest(it.worker) {
                (it.deed)(self);
            } else {
                self.worktrees.waiting.push(it);
            }
        }
    }

    /// Whether the job of a worker is over and nobody does anything there.
    pub fn is_at_rest(&self, worker: SessionId) -> bool {
        let program = self.programs.get(&worker);
        self.known(worker).is_ok_and(|session| {
            !session.has_open_job()
                && !session.state.is_running()
                && !self.worktrees.is_busy(worker)
                && !program.is_some_and(|it| it.is_sent_something() || it.is_done || it.is_ending())
        })
    }

    /// Removes the worktree of a session in the background if no more is lost than what is
    /// `accepted`. What is left otherwise is for the user to decide on. A session that needs its
    /// worktree again gets it back. While something else is done in the worktree, it stays.
    pub fn clear_away(
        &mut self,
        id: SessionId,
        worktree: Worktree,
        accepted: impl FnOnce(&Git) -> Result<Loss, Error> + Send + 'static,
    ) {
        if self.worktrees.is_busy(id) {
            if self.known(id).is_err() {
                self.worktrees.orphans.insert(id, worktree);
            }
            return;
        }
        self.run_deed(
            [id],
            true,
            move |git| git.remove(&worktree, &accepted(git)?),
            move |core, removed| {
                if core.known(id).is_err() {
                    core.look_for_leftovers();
                } else if removed.is_err() || core.worktrees.is_followed(id) {
                    core.look(id);
                }
            },
        );
    }

    /// Looks at what is left in the worktree of a worker whose job is over and who has gone. If
    /// that is nothing, the worktree goes, too.
    pub fn tidy_up(&mut self, worker: SessionId) {
        let session = self.known(worker);
        let is_over = session.is_ok_and(|it| it.verdict.is_some() && it.worktree.is_some());
        if is_over && !self.quitting {
            self.worktrees.spare(worker);
            if !self.worktrees.is_busy(worker) {
                self.look(worker);
            }
        }
    }

    pub fn follow_review(&mut self, worker: SessionId, feed: Feed<Result<Review, Refused>>) {
        let watched = self.worktrees.watched.entry(worker).or_default();
        if let Some(review) = &watched.review {
            feed.tell(|news| *news = Some(review.clone()));
        }
        watched.feeds.push(feed);
        watched.is_stale = true;
    }

    /// Whether a worker's changes still wait to be settled, so that a merge by hand has to be
    /// noticed even while nobody has opened them.
    fn awaits_landing(&self, worker: SessionId) -> bool {
        self.known(worker).is_ok_and(|session| {
            session.worktree.is_some()
                && !session.has_open_job()
                && !session.state.is_running()
                && session
                    .landing
                    .as_ref()
                    .is_some_and(|landing| !landing.is_over())
        })
    }

    /// When mia will look at changes or a pull request again.
    pub fn next_review(&self) -> Option<Timestamp> {
        if self.quitting {
            return None;
        }
        let unseen = self
            .ledger
            .workbench()
            .sessions
            .iter()
            .any(|it| self.awaits_landing(it.id) && !self.worktrees.watched.contains_key(&it.id))
            .then_some(Timestamp::MIN);
        let looks = self
            .worktrees
            .watched
            .iter()
            .filter_map(|(worker, watched)| {
                watched.due(
                    self.worktrees.is_busy(*worker),
                    self.awaits_landing(*worker),
                )
            });
        looks
            .chain(unseen)
            .chain(self.next_look_at_pull_requests())
            .min()
    }

    /// Looks again at the changes whose turn it is.
    pub fn look_at_changes(&mut self) {
        if self.quitting {
            return;
        }
        let now = self.now();
        let open: Vec<_> = self
            .ledger
            .workbench()
            .sessions
            .iter()
            .map(|session| session.id)
            .filter(|worker| self.awaits_landing(*worker))
            .collect();
        for worker in &open {
            self.worktrees.watched.entry(*worker).or_default();
        }
        let deeds = &self.worktrees.deeds;
        self.worktrees.watched.retain(|worker, watched| {
            watched.feeds.retain(Feed::is_followed);
            watched.under_way.is_some()
                || watched.is_spare
                || watched.is_stale
                || !watched.feeds.is_empty()
                || open.contains(worker)
                || deeds.contains_key(worker)
        });
        let due: Vec<_> = self
            .worktrees
            .watched
            .iter()
            .filter(|(id, it)| {
                it.due(self.worktrees.is_busy(**id), open.contains(id))
                    .is_some_and(|due| due <= now)
            })
            .map(|(worker, _)| *worker)
            .collect();
        for worker in due {
            self.look(worker);
        }
    }

    /// Looks at the changes of a worker, whether somebody follows them or not.
    pub fn look(&mut self, worker: SessionId) {
        let ground = self.ground_of(worker);
        let is_held = self.worktrees.is_busy(worker);
        let watched = self.worktrees.watched.entry(worker).or_default();
        watched.is_stale = watched.under_way.is_some();
        if is_held || watched.is_stale {
            return;
        }
        watched.number += 1;
        let number = watched.number;
        let ground = match ground {
            Ok(ground) => ground,
            Err(refused) => return self.reviewed(worker, number, Err(refused), Duration::ZERO),
        };
        let cancel = Cancel::new();
        watched.under_way = Some(cancel.clone());
        let git = self.git(cancel);
        self.in_background(
            move || {
                let begun = Instant::now();
                (look(&git, &ground), begun.elapsed())
            },
            move |core, (seen, took)| {
                core.reviewed(worker, number, seen.map_err(refused), took);
            },
        );
    }

    fn reviewed(
        &mut self,
        worker: SessionId,
        number: u32,
        seen: Result<(Look, Review), Refused>,
        took: Duration,
    ) {
        let now = self.now();
        let watched = self.worktrees.watched.get_mut(&worker);
        let Some(watched) = watched.filter(|watched| watched.number == number) else {
            return;
        };
        // If the worker has done something since this look began, only the next one tells what it
        // has left.
        let is_outdated = watched.is_stale;
        let is_spare = !is_outdated && std::mem::take(&mut watched.is_spare);
        watched.under_way = None;
        watched.last = Some((now, took.try_into().unwrap_or(LATER)));
        let (look, review) = match seen {
            Ok((look, review)) => (Some(look), Ok(review)),
            Err(refused) => (None, Err(refused)),
        };
        let old = std::mem::replace(&mut watched.look, look);
        // Its files are deleted with it, and there can be many.
        thread::spawn(move || drop(old));
        if watched.review.as_ref() != Some(&review) {
            watched.review = Some(review.clone());
            let tell = |feed: &Feed<_>| feed.tell(|news| *news = Some(review.clone()));
            watched.feeds.retain(tell);
        }
        if self.known(worker).is_err() {
            self.worktrees.watched.remove(&worker);
        } else if let Ok(review) = review
            && !is_outdated
        {
            self.have_seen(worker, &review, is_spare);
        }
    }

    fn ground_of(&self, id: SessionId) -> Result<Ground, Refused> {
        let session = self.known(id)?;
        if !session.changes_in_place() {
            return self.worktree_of(id).map(Ground::Worktree);
        }
        let project = session.project;
        let project = project.and_then(|it| self.ledger.workbench().project(it));
        let folder = project.and_then(Project::folder);
        folder.map(Ground::Project).ok_or(Hurdle::NotTrusted.into())
    }

    /// Where a worker has its changes.
    pub fn worktree_of(&self, worker: SessionId) -> Result<Worktree, Refused> {
        let session = self.known(worker)?;
        if session.worktree.is_none() {
            return Err(Hurdle::Gone.into());
        }
        let worktree = self.trusted_worktree(session);
        worktree.ok_or(Hurdle::NotTrusted.into())
    }

    /// Compares a file as it was when somebody looked at the changes the last time.
    pub fn compare(&mut self, worker: SessionId, file: ChangedFile, answer: Sender<String>) {
        let watched = self.worktrees.watched.get(&worker);
        let Some(look) = watched.and_then(|watched| watched.look.clone()) else {
            let _ = answer.try_send(Err(Hurdle::Changed.into()));
            return;
        };
        if let Err(refused) = self.ground_of(worker) {
            return drop(answer.try_send(Err(refused)));
        }
        let git = self.git(Cancel::new());
        self.in_background(
            move || git.compare(&look, &file).map_err(refused),
            move |_, compared| drop(answer.try_send(compared)),
        );
    }

    /// What would be lost with the worktree of a worker.
    pub fn loss(&mut self, worker: SessionId, answer: Sender<Loss>) {
        self.with_worktree(worker, answer, |git, worktree| git.loss(worktree));
    }

    pub fn list_files(
        &mut self,
        project: ProjectId,
        session: Option<SessionId>,
        answer: Sender<Vec<String>>,
    ) {
        if let Some(worker) = session.filter(|id| self.worktree_of(*id).is_ok()) {
            return self.with_worktree(worker, answer, |git, worktree| git.files_of(worktree));
        }
        let project = self.ledger.workbench().project(project);
        let Some(folder) = project.and_then(Project::folder) else {
            return drop(answer.try_send(Err(Obstacle::NotTrusted.into())));
        };
        let git = self.git(Cancel::new());
        self.in_background(
            move || git.files(&folder).map_err(refused),
            move |_, files| drop(answer.try_send(files)),
        );
    }

    fn with_worktree<T: Send + 'static>(
        &mut self,
        worker: SessionId,
        answer: Sender<T>,
        work: impl FnOnce(&Git, &Worktree) -> Result<T, Error> + Send + 'static,
    ) {
        match self.worktree_of(worker) {
            Ok(worktree) => {
                let git = self.git(Cancel::new());
                self.in_background(
                    move || work(&git, &worktree).map_err(refused),
                    move |_, outcome| drop(answer.try_send(outcome)),
                );
            }
            Err(refused) => drop(answer.try_send(Err(refused))),
        }
    }

    pub fn look_for_leftovers(&mut self) {
        let projects = self.ledger.workbench().projects.iter();
        for project in projects.map(|project| project.id).collect::<Vec<_>>() {
            self.look_for_leftovers_of(project);
        }
    }

    /// Looks for leftover worktrees in a project, if the user trusts it.
    pub fn look_for_leftovers_of(&mut self, project: ProjectId) {
        let known = self.ledger.workbench().project(project);
        let Some(folder) = known.and_then(Project::folder) else {
            return;
        };
        let root = self.worktrees.root.clone();
        self.run_project_tidy(
            project,
            move |git| git.worktrees(&folder, &root).unwrap_or_default(),
            move |core, mut found| {
                found.retain(|worktree| !core.is_in_use(worktree));
                core.run_project_tidy(
                    project,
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

    /// Removes a leftover worktree, now that the user knows what is lost with it.
    pub fn clear_leftover(
        &mut self,
        id: ProjectId,
        leftover: Arc<Leftover>,
    ) -> Result<(), Refused> {
        let project: &mut Project = self.ledger.edit(id).ok_or(Refused::Gone)?;
        let mut known = project.leftovers.iter();
        let place = known.position(|it| it.worktree == leftover.worktree);
        project.leftovers.remove(place.ok_or(Refused::Gone)?);
        self.run_project_tidy(
            id,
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
        let of_orphans = self.worktrees.orphans.values();
        let mut used = of_sessions.chain(of_missions).chain(of_orphans);
        used.any(|it| it.path == worktree.path)
    }
}

fn look(git: &Git, ground: &Ground) -> Result<(Look, Review), Error> {
    let (look, standing) = match ground {
        Ground::Worktree(worktree) => {
            let look = git.changes(worktree)?;
            let standing = git.standing(worktree, &look)?;
            (look, standing)
        }
        Ground::Project(folder) => {
            let (look, branch) = git.uncommitted(folder)?;
            (look, Standing::InPlace { branch })
        }
    };
    let changes = look.changes.clone();
    Ok((look, Review { changes, standing }))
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

pub fn refused(error: Error) -> Refused {
    Hurdle::from(error).into()
}
