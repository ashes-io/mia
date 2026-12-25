//! What becomes of a worker's changes once its job is over. The bot has the first word, and only
//! the user decides. mia does what they say, tells the bot, and clears away what nobody needs any
//! more. By itself it merges, publishes and discards nothing.

use std::collections::HashMap;

use mia_domain::{
    Cancel, Cause, CommitId, Deed, Fate, Item, ItemId, ItemState, Kind, Landing, LandingState,
    Loss, MailStep, Manner, Party, PullRequest, Refused, Review, Session, SessionId, SessionState,
    Snapshot, Standing, Worktree,
};
use mia_git::{Error, Git, GitHub};

use crate::{
    core::{Core, Receipt, new_id},
    mail::Waiting,
    programs::Program,
    review::refused,
};

impl Core {
    /// Does what the user wants with a worker's changes, and answers once that is done.
    pub fn deal_with_changes(&mut self, worker: SessionId, deed: Deed, receipt: Receipt) {
        let decides = matches!(
            deed,
            Deed::Merge { .. } | Deed::Propose { .. } | Deed::Discard(_)
        );
        let mission = self.ledger.workbench().mission_of(worker);
        if decides && mission.is_some_and(|mission| !mission.is_over()) {
            return self.acknowledge(Err(Refused::InMission), receipt);
        }
        let outcome = match deed {
            Deed::PutOff => self.put_off(worker),
            Deed::SendBack(text) => self.send_back(worker, text),
            Deed::Discuss(text) => self.discuss(worker, text),
            Deed::Commit { seen, message } => {
                return self.change_worktree(
                    worker,
                    receipt,
                    move |git, worktree| git.commit(worktree, &seen, &message),
                    move |core, _| core.look(worker),
                );
            }
            Deed::Merge { seen, message } => {
                return self.change_worktree(
                    worker,
                    receipt,
                    move |git, worktree| git.commit_and_merge(worktree, &seen, &message),
                    move |core, commit| {
                        let text = format!("The user has merged these changes, as {commit}.");
                        core.are_merged(worker, commit, text);
                        core.leave_worktree(worker);
                    },
                );
            }
            Deed::Propose {
                seen,
                message,
                title,
                text,
            } => {
                return self.change_worktree(
                    worker,
                    receipt,
                    move |git, worktree| {
                        let commit = git.commit(worktree, &seen, &message)?;
                        let github = GitHub::new(git.clone());
                        let opened = github.open(worktree, &commit, &title, &text)?;
                        let head = Some(commit);
                        Ok((opened, Snapshot { head, ..seen }))
                    },
                    move |core, (opened, snapshot)| {
                        core.are_proposed(worker, opened, snapshot);
                        core.look(worker);
                    },
                );
            }
            Deed::Discard(loss) => {
                return self.change_worktree(
                    worker,
                    receipt,
                    move |git, worktree| git.remove(worktree, &loss),
                    move |core, ()| {
                        let text = "The user has discarded these changes. They are gone for good.";
                        core.decide(worker, Fate::Discarded, text.into());
                        core.leave_worktree(worker);
                    },
                );
            }
        };
        self.acknowledge(outcome, receipt);
    }

    /// Does something in the worktree of a worker while nobody else does, and answers after that.
    fn change_worktree<T: Send + 'static>(
        &mut self,
        worker: SessionId,
        receipt: Receipt,
        work: impl FnOnce(&Git, &Worktree) -> Result<T, Error> + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        let worktree = match self.free_worktree(worker) {
            Ok(worktree) => worktree,
            Err(refused) => return self.acknowledge(Err(refused), receipt),
        };
        let cancel = Cancel::new();
        let git = self.git(cancel.clone());
        self.hold_worktree(worker, cancel);
        let place = worktree.clone();
        self.in_background(
            move || work(&git, &place).map_err(|error| git.cause(&place, error)),
            move |core, outcome| {
                core.release_worktree(worker);
                let outcome = match outcome {
                    Ok(done) => {
                        then(core, done);
                        Ok(())
                    }
                    Err(_) if core.quitting => Err(Refused::Quitting),
                    Err(error) => {
                        core.look(worker);
                        Err(refused(error))
                    }
                };
                core.acknowledge(outcome, receipt);
                if core.known(worker).is_err() {
                    core.clear_away(worker, worktree, |_| Ok(Loss::default()));
                }
            },
        );
    }

    pub fn hold_worktree(&mut self, worker: SessionId, cancel: Cancel) {
        self.reviews.hold(worker);
        self.deeds.insert(worker, cancel);
    }

    pub fn release_worktree(&mut self, worker: SessionId) {
        self.deeds.remove(&worker);
        self.stirred = true;
    }

    /// The worktree of a worker whose job is over, if nobody is at work in it.
    pub fn free_worktree(&self, worker: SessionId) -> Result<Worktree, Refused> {
        let worktree = self.worktree_of(worker)?;
        match self.is_at_rest(worker) {
            true => Ok(worktree),
            false => Err(Refused::AtWork),
        }
    }

    /// Whether the job of a worker is over and nobody does anything there.
    pub fn is_at_rest(&self, worker: SessionId) -> bool {
        let program = self.programs.get(&worker);
        self.known(worker).is_ok_and(|session| {
            !session.has_open_job()
                && !session.state.is_running()
                && !self.deeds.contains_key(&worker)
                && !program.is_some_and(|it| it.is_sent_something() || it.is_done || it.is_ending())
        })
    }

    /// Nobody needs the worktree of a worker any more, so its program ends, too.
    fn leave_worktree(&mut self, worker: SessionId) {
        if self.programs.contains_key(&worker) {
            self.end_program(worker, false);
        } else if let Ok(worktree) = self.worktree_of(worker) {
            self.clear_away(worker, worktree, |_| Ok(Loss::default()));
        }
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
        if self.deeds.contains_key(&id) {
            return;
        }
        let git = self.git(Cancel::new());
        self.hold_worktree(id, Cancel::new());
        self.in_background(
            move || git.remove(&worktree, &accepted(&git)?),
            move |core, removed| {
                core.release_worktree(id);
                if core.known(id).is_err() {
                    core.look_for_leftovers();
                } else if removed.is_err() || core.reviews.is_followed(id) {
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
        if is_over && !self.quitting && !self.deeds.contains_key(&worker) {
            self.reviews.spare(worker);
            self.look(worker);
        }
    }

    /// Takes note of what a worker has left in its worktree. If that `is_spare`, it is removed
    /// unless there is something in it.
    pub fn have_seen(&mut self, worker: SessionId, review: &Review, is_spare: bool) {
        let now = self.now();
        let Ok(session) = self.known(worker) else {
            return;
        };
        if session.has_open_job() || session.state.is_running() {
            return;
        }
        if let Some(mission) = self.ledger.workbench().mission_of(worker) {
            let manner = mission.member(worker).map(|member| mission.manner(member));
            let changes = manner == Some(Manner::Changes);
            // They may get more to look at, and what they have built there saves time then.
            let is_kept = manner == Some(Manner::Judges) && !mission.is_over();
            if !changes
                && is_spare
                && !is_kept
                && let Ok(worktree) = self.free_worktree(worker)
            {
                // What it has written was only for itself.
                let tree = worktree.clone();
                self.clear_away(worker, worktree, move |git| git.loss(&tree));
                return;
            }
            if !changes || !mission.is_over() {
                return;
            }
        }
        let was = session.landing.clone();
        let is_open = was.as_ref().is_some_and(|landing| !landing.is_over());
        let landing = match review.standing {
            // Someone has merged them without mia.
            Standing::Contained if is_open => {
                let text = "These changes are in the project now, as the user wanted.";
                self.decide(worker, Fate::Merged, text.into());
                return self.leave_worktree(worker);
            }
            Standing::Contained | Standing::Nothing => {
                if is_spare && let Ok(worktree) = self.free_worktree(worker) {
                    self.clear_away(worker, worktree, |_| Ok(Loss::default()));
                }
                was.filter(Landing::is_over)
            }
            _ => Some(next_landing(was, review, now)),
        };
        if session_landing(self, worker) != landing.as_ref() {
            if let Ok(session) = self.existing(worker) {
                session.landing = landing;
            }
            self.stirred = true;
        }
    }

    /// After a turn that was not for its job, a worker may leave other changes than before.
    pub fn look_after_turn(&mut self, id: SessionId) {
        self.reviews.touch(id);
        let session = self.known(id);
        let is_over = session.is_ok_and(|it| it.verdict.is_some() && it.worktree.is_some());
        let program = self.programs.get(&id);
        if is_over && program.is_some_and(|program| !program.is_done) {
            self.look(id);
        }
    }

    /// The bots that have had their say leave the rest to the user.
    pub fn ask_about_changes(&mut self) {
        let sessions = self.ledger.workbench().sessions.iter();
        let with_bot = sessions.filter(|session| {
            let landing = session.landing.as_ref();
            landing.is_some_and(|landing| landing.state == LandingState::WithBot)
        });
        let with_bot: Vec<_> = with_bot.collect();
        if with_bot.is_empty() {
            return;
        }
        let mail = self.waiting_mail();
        let undecided = with_bot
            .into_iter()
            .filter(|worker| !self.has_first_word(worker, &mail));
        for worker in undecided.map(|worker| worker.id).collect::<Vec<_>>() {
            self.enter_landing(worker, LandingState::Undecided);
        }
    }

    /// Whether the bot of a worker is about to say something about its changes, as far as mia
    /// knows: it is in a turn or will soon be, or another worker of the item is not done.
    fn has_first_word(&self, worker: &Session, mail: &HashMap<Party, Waiting>) -> bool {
        let workbench = self.ledger.workbench();
        let superior = workbench.superior(worker).filter(|superior| {
            let space = workbench.space_of(*superior);
            space.is_some_and(|space| !workbench.is_paused(space))
        });
        let home = superior.and_then(|it| workbench.session(self.reader(it)?));
        let Some(home) = home else {
            return false;
        };
        let mail = superior.and_then(|it| mail.get(&it));
        let mut others = worker
            .item()
            .into_iter()
            .flat_map(|it| workbench.workers(it));
        if others.any(Session::has_open_job) {
            return true;
        }
        match home.state {
            SessionState::Starting | SessionState::Working | SessionState::Asking(_) => true,
            SessionState::CannotStart(_) | SessionState::Unresponsive | SessionState::Unknown => {
                false
            }
            _ if home.state.waits_until(self.now()).is_some() => false,
            _ => {
                let program = self.programs.get(&home.id);
                program.is_some_and(Program::is_sent_something)
                    || home.queue.next().is_some()
                    || mail.is_some_and(|mail| {
                        !matches!(self.next_mail_step(home, mail), MailStep::Hold(_))
                    })
            }
        }
    }

    fn enter_landing(&mut self, worker: SessionId, state: LandingState) {
        let now = self.now();
        if let Ok(session) = self.existing(worker)
            && let Some(landing) = &mut session.landing
        {
            landing.enter(state, now);
        }
    }

    /// The user has answered the bot in words, which says first what it makes of them.
    pub fn leave_to_bot(&mut self, worker: SessionId) {
        if self.known(worker).is_ok_and(Session::is_undecided) {
            self.enter_landing(worker, LandingState::WithBot);
        }
    }

    /// The user has decided what becomes of a worker's changes. That answers what its bot has
    /// asked about them, and the bot hears of it.
    fn decide(&mut self, worker: SessionId, fate: Fate, text: String) {
        self.enter_landing(worker, LandingState::Decided(fate));
        let now = self.now();
        let items = self.ledger.workbench().items.iter();
        let is_about_them = |item: &&Item| matches!(item.state(), ItemState::NeedsYou(it) if it.changes_of == Some(worker));
        let answered: Vec<ItemId> = items.filter(is_about_them).map(|item| item.id).collect();
        for item in answered {
            if let Some(item) = self.ledger.edit::<Item>(item) {
                let _ = item.proceed(now);
            }
        }
        let workbench = self.ledger.workbench();
        let session = workbench.session(worker);
        if let Some((to, item)) = session.and_then(|it| Some((workbench.superior(it)?, it.item())))
        {
            // It follows from what the user does here and now, and from nothing said before.
            let cause = Cause::new(new_id());
            let from = Party::Worker(worker);
            let _ = self.store(from, to, Kind::Landing(fate), text, item, cause);
        }
    }

    fn are_merged(&mut self, worker: SessionId, commit: CommitId, text: String) {
        self.decide(worker, Fate::Merged, text);
        // If the user has more for this worker to do, it goes on from there.
        if let Ok(session) = self.existing(worker)
            && let Some(worktree) = &mut session.worktree
        {
            worktree.start = commit;
        }
    }

    fn are_proposed(&mut self, worker: SessionId, opened: PullRequest, snapshot: Snapshot) {
        let text = format!(
            "The user has opened pull request #{} with these changes: {}\n\nYou will hear when \
             it is merged.",
            opened.number, opened.url
        );
        if let Ok(session) = self.existing(worker)
            && let Some(landing) = &mut session.landing
        {
            landing.pull_request = Some(opened);
            landing.extent.snapshot = snapshot;
        }
        self.decide(worker, Fate::Proposed, text);
    }

    /// GitHub has said how the pull request of a worker is doing.
    pub fn have_heard_of(&mut self, worker: SessionId, news: PullRequest) {
        use mia_domain::PullRequestState::{Closed, Merged};
        let landing = session_landing(self, worker).cloned();
        let Some(landing) = landing.filter(|it| it.pull_request.as_ref() != Some(&news)) else {
            return;
        };
        let proposed = landing.extent.snapshot.clone();
        if let Ok(session) = self.existing(worker) {
            session.landing = Some(Landing {
                pull_request: Some(news.clone()),
                ..landing
            });
        }
        match news.state {
            Closed => self.enter_landing(worker, LandingState::Undecided),
            Merged => {
                let number = news.number;
                let text = format!("Pull request #{number} with these changes is merged.");
                self.are_merged(worker, news.head.clone(), text);
                let is_free = self.free_worktree(worker);
                if let Ok(worktree) = is_free
                    && !self.programs.contains_key(&worker)
                {
                    let tree = worktree.clone();
                    self.clear_away(worker, worktree, move |git| {
                        let loss = git.loss(&tree)?;
                        let is_all_merged = is_only(&loss, &proposed, &news.head);
                        Ok(if is_all_merged { loss } else { Loss::default() })
                    });
                }
            }
            _ => {}
        }
        self.stirred = true;
    }

    fn put_off(&mut self, worker: SessionId) -> Result<(), Refused> {
        self.require_landing(worker)?;
        let text = "The user has not decided yet what becomes of these changes, and does not \
                    want to be asked again. They stay where they are.";
        self.decide(worker, Fate::PutOff, text.into());
        Ok(())
    }

    fn require_landing(&self, worker: SessionId) -> Result<(), Refused> {
        let landing = self.known(worker)?.landing.as_ref();
        let is_open = landing.is_some_and(|landing| !landing.is_over());
        is_open.then_some(()).ok_or(Refused::Gone)
    }

    /// The user has more for the worker to do. If its job was over, it is open again and ends
    /// with another report.
    fn send_back(&mut self, worker: SessionId, text: String) -> Result<(), Refused> {
        if !self.known(worker)?.is_worker() {
            return Err(Refused::Gone);
        }
        if self.deeds.contains_key(&worker) {
            return Err(Refused::AtWork);
        }
        self.say(worker, text.into(), false)?;
        if let Some(item) = self.known(worker)?.item() {
            self.withdraw_work(item);
        }
        if self.reopen_job(worker) {
            let text = "The user has looked at these changes and sent the worker back to its \
                        job, with words of their own. Another report will come.";
            self.decide(worker, Fate::SentBack, text.into());
        }
        Ok(())
    }

    /// Has a worker go on with its job, which ends with another report. `false` if it is not over
    /// anyway.
    pub fn reopen_job(&mut self, worker: SessionId) -> bool {
        let now = self.now();
        let session = self.ledger.edit::<Session>(worker);
        let Some(session) = session.filter(|session| session.verdict.is_some()) else {
            return false;
        };
        session.verdict = None;
        let item = session.item();
        self.reopen_call(worker);
        if let Some(program) = self.programs.get_mut(&worker) {
            program.is_done = false;
            program.is_reminded = false;
        }
        if let Some(item) = item.and_then(|item| self.ledger.edit::<Item>(item))
            && !matches!(item.state(), ItemState::NeedsYou(_))
        {
            item.reopen(now);
            let _ = item.proceed(now);
        }
        true
    }

    fn discuss(&mut self, worker: SessionId, text: String) -> Result<(), Refused> {
        let session = self.known(worker)?;
        let superior = self.ledger.workbench().superior(session);
        let Some(Party::Bot(superior)) = superior else {
            return Err(Refused::Gone);
        };
        let home = self.home(superior)?;
        self.say(home, text.into(), false)?;
        self.leave_to_bot(worker);
        Ok(())
    }
}

fn session_landing(core: &Core, worker: SessionId) -> Option<&Landing> {
    core.known(worker).ok()?.landing.as_ref()
}

/// How it goes on with changes that are not in the target.
fn next_landing(was: Option<Landing>, review: &Review, now: jiff::Timestamp) -> Landing {
    let extent = review.changes.extent();
    let Some(mut landing) = was else {
        return Landing::new(extent, now);
    };
    let is_new = match landing.state {
        LandingState::Decided(Fate::SentBack) => true,
        LandingState::Decided(Fate::Proposed | Fate::Merged | Fate::Discarded) => {
            landing.extent.snapshot != extent.snapshot
        }
        LandingState::Decided(Fate::PutOff) | LandingState::WithBot | LandingState::Undecided => {
            false
        }
    };
    if is_new {
        landing.enter(LandingState::WithBot, now);
    }
    landing.extent = extent;
    landing
}

/// Whether nothing would be lost but what was proposed, up to its last commit.
fn is_only(loss: &Loss, proposed: &Snapshot, head: &CommitId) -> bool {
    let last = loss.commits.first();
    loss.files.is_empty()
        && loss.repositories.is_empty()
        && loss.tree.as_ref().is_none_or(|tree| *tree == proposed.tree)
        && last.is_none_or(|commit| commit.id == *head)
}
