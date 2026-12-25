//! Looking at what workers have changed: again and again while somebody follows it, and once when
//! mia itself has to know.

use std::{
    collections::HashMap,
    thread,
    time::{Duration, Instant},
};

use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    Cancel, ChangedFile, Hurdle, InCommon, Loss, Mission, PartStanding, Party, Refused, Review,
    SessionId, Worktree,
};
use mia_git::{Error, Git, Look};
use mia_models::{Draft, Helper};

use crate::{core::Core, follower::Feed, launch::Sender};

/// How long after a look the next one begins if the worker has done something, if somebody
/// follows the changes, and if nobody follows them while a landing is still open: others can
/// change files and branches, too. After a long look all of them are longer.
const SOON: SignedDuration = SignedDuration::from_secs(1);
const LATER: SignedDuration = SignedDuration::from_secs(5);
const UNSEEN: SignedDuration = SignedDuration::from_secs(15);

/// What is known of the changes of each worker that somebody looks at.
#[derive(Default)]
pub struct Reviews(HashMap<SessionId, Watched>);

#[derive(Default)]
struct Watched {
    feeds: Vec<Feed<Result<Review, Refused>>>,
    /// Tells the look that is under way from one that nobody waits for any more.
    number: u32,
    under_way: Option<Cancel>,
    /// The worktree is being changed, and is looked at after that.
    is_held: bool,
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
    /// When to look again. `None` while nobody has to.
    fn due(&self, awaits_landing: bool) -> Option<Timestamp> {
        let (end, took) = match self.last {
            _ if self.is_held || self.under_way.is_some() => return None,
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

impl Reviews {
    /// Whether a look is under way.
    pub fn is_empty(&self) -> bool {
        self.0.values().all(|watched| watched.under_way.is_none())
    }

    pub fn cancel(&self) {
        let looks = self.0.values().filter_map(|it| it.under_way.as_ref());
        looks.for_each(Cancel::cancel);
    }

    /// The worker has done something, so its changes may be others now.
    pub fn touch(&mut self, worker: SessionId) {
        if let Some(watched) = self.0.get_mut(&worker) {
            watched.is_stale = true;
        }
    }

    /// Keeps everyone from looking, because the worktree is about to be changed.
    pub fn hold(&mut self, worker: SessionId) {
        if let Some(watched) = self.0.get_mut(&worker) {
            watched.is_held = true;
            watched.number += 1;
            if let Some(look) = watched.under_way.take() {
                look.cancel();
            }
        }
    }

    pub fn release(&mut self, worker: SessionId) {
        if let Some(watched) = self.0.get_mut(&worker) {
            watched.is_held = false;
        }
    }

    /// Nobody works in the worktree of this worker any more.
    pub fn spare(&mut self, worker: SessionId) {
        self.0.entry(worker).or_default().is_spare = true;
    }

    pub fn is_followed(&self, worker: SessionId) -> bool {
        self.0.contains_key(&worker)
    }
}

impl Core {
    pub fn follow_review(&mut self, worker: SessionId, feed: Feed<Result<Review, Refused>>) {
        let watched = self.reviews.0.entry(worker).or_default();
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
            .any(|it| self.awaits_landing(it.id) && !self.reviews.0.contains_key(&it.id))
            .then_some(Timestamp::MIN);
        let looks = self
            .reviews
            .0
            .iter()
            .filter_map(|(worker, watched)| watched.due(self.awaits_landing(*worker)));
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
            self.reviews.0.entry(*worker).or_default();
        }
        self.reviews.0.retain(|worker, watched| {
            watched.feeds.retain(Feed::is_followed);
            watched.under_way.is_some()
                || watched.is_spare
                || watched.is_stale
                || !watched.feeds.is_empty()
                || open.contains(worker)
        });
        let watched = self.reviews.0.iter();
        let due =
            watched.filter(|(id, it)| it.due(open.contains(id)).is_some_and(|due| due <= now));
        for worker in due.map(|(worker, _)| *worker).collect::<Vec<_>>() {
            self.look(worker);
        }
    }

    /// Looks at the changes of a worker, whether somebody follows them or not.
    pub fn look(&mut self, worker: SessionId) {
        let worktree = self.worktree_of(worker);
        let watched = self.reviews.0.entry(worker).or_default();
        watched.is_held = self.deeds.contains_key(&worker);
        watched.is_stale = watched.under_way.is_some();
        if watched.is_held || watched.is_stale {
            return;
        }
        watched.number += 1;
        let number = watched.number;
        let worktree = match worktree {
            Ok(worktree) => worktree,
            Err(refused) => return self.reviewed(worker, number, Err(refused), Duration::ZERO),
        };
        let cancel = Cancel::new();
        watched.under_way = Some(cancel.clone());
        let git = self.git(cancel);
        self.in_background(
            move || {
                let begun = Instant::now();
                (look(&git, &worktree), begun.elapsed())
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
        let watched = self.reviews.0.get_mut(&worker);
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
            self.reviews.0.remove(&worker);
        } else if let Ok(review) = review
            && !is_outdated
        {
            self.have_seen(worker, &review, is_spare);
        }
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
        let watched = self.reviews.0.get(&worker);
        let Some(look) = watched.and_then(|watched| watched.look.clone()) else {
            let _ = answer.try_send(Err(Hurdle::Changed.into()));
            return;
        };
        self.with_worktree(worker, answer, move |git, _| git.compare(&look, &file));
    }

    /// What would be lost with the worktree of a worker.
    pub fn loss(&mut self, worker: SessionId, answer: Sender<Loss>) {
        self.with_worktree(worker, answer, |git, worktree| git.loss(worktree));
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

    /// Has a helper write about the changes of a worker.
    pub fn draft_about_changes(
        &mut self,
        worker: SessionId,
        helper: Helper,
        answer: Sender<Draft>,
    ) {
        let prefix = self
            .ledger
            .workbench()
            .landed_mission(worker)
            .cloned()
            .map(|mission| self.mission_material(&mission))
            .unwrap_or_default();
        match self.worktree_of(worker) {
            Ok(worktree) => {
                let git = self.git(Cancel::new());
                self.in_background(
                    move || material(&git, &worktree, helper),
                    move |core, material| match material {
                        Ok(material) => core.draft(helper, prefix + &material, answer),
                        Err(error) => drop(answer.try_send(Err(refused(error)))),
                    },
                );
            }
            Err(refused) => drop(answer.try_send(Err(refused))),
        }
    }

    /// What a mission set out to do, what each part came to, and how it was judged, for a helper
    /// that drafts its commit message or pull request.
    fn mission_material(&self, mission: &Mission) -> String {
        let workbench = self.ledger.workbench();
        let report = workbench.mission_report(mission);
        let custom = &mission.terms.duties;
        let mut out = String::new();
        if let Some(goal) = report.goal {
            out += &format!("Goal: #{}, {}\n", goal.number, goal.title.trim());
            if !goal.done_means.trim().is_empty() {
                out += &format!("Done when: {}\n", goal.done_means.trim());
            }
        }
        if !report.requirements.is_empty() {
            out += "\nBrief:\n";
            for entry in &report.requirements {
                let how = match entry.finding {
                    Some(finding) if finding.is_met => format!("met ({})", finding.how.trim()),
                    Some(finding) => format!("not met ({})", finding.how.trim()),
                    None => "not audited".into(),
                };
                out += &format!("- {}: {how}\n", entry.requirement.text.trim());
            }
        }
        if !report.parts.is_empty() {
            out += "\nItems:\n";
            for part in &report.parts {
                let status = match part.standing {
                    PartStanding::Joined => "done",
                    PartStanding::PutOff => "put off",
                    PartStanding::StayedOpen => "stayed open",
                };
                let mut line = format!(
                    "- #{} {} ({status})",
                    part.item.number,
                    part.item.title.trim()
                );
                if let Some(builder) = part.built_by {
                    line += &format!(", built by `{}`", self.name_of(Party::Worker(builder)));
                }
                for judge in &part.judged_by {
                    let who = self.name_of(Party::Worker(judge.session));
                    let shared = match judge.shares {
                        Some(InCommon::AgentAndModel) => ", same agent and model",
                        Some(InCommon::Agent) => ", same agent",
                        None => "",
                    };
                    line += &format!(
                        "; {} `{who}`{shared}: {}",
                        judge.duty.name(custom),
                        judge.checked.trim()
                    );
                }
                out += &line;
                out += "\n";
            }
        }
        out += "\n";
        out
    }
}

fn look(git: &Git, worktree: &Worktree) -> Result<(Look, Review), Error> {
    let look = git.changes(worktree)?;
    let standing = git.standing(worktree, &look)?;
    let changes = look.changes.clone();
    Ok((look, Review { changes, standing }))
}

/// What a helper has to read before it writes about changes: messages of commits, and then the
/// changed lines.
fn material(git: &Git, worktree: &Worktree, helper: Helper) -> Result<String, Error> {
    let look = git.changes(worktree)?;
    let head = look.snapshot.head.as_ref().unwrap_or(&look.base);
    let (messages, since) = match helper {
        Helper::PullRequest => (git.messages(worktree, head, Some(&look.base))?, &look.base),
        _ if look.uncommitted.is_empty() => (git.messages(worktree, &look.base, None)?, &look.base),
        // Only what no commit has yet, in the style of those before.
        _ => (git.messages(worktree, head, None)?, head),
    };
    let files: Vec<_> = if since == head {
        look.uncommitted.clone()
    } else {
        look.files.iter().map(|file| file.path.clone()).collect()
    };
    Ok(messages + &git.patch(&look, since, &files)?)
}

pub fn refused(error: Error) -> Refused {
    Hurdle::from(error).into()
}
