//! What mia sees of GitHub: for automations, where one look at a project serves all that watch it,
//! and of the pull requests that workers' changes are in.

use std::collections::{BTreeSet, HashMap};

use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    Automation, AutomationId, EventKind, Failure, Fate, LandingState, ProjectId, Run, SessionId,
    Wake,
};
use mia_git::{Error, GitHub, News};

use crate::{automations::Errand, core::Core};

/// How long after one look at a project or a pull request the next one begins.
const PAUSE: SignedDuration = SignedDuration::from_mins(1);

pub enum Look {
    UnderWay(Errand),
    /// The next one is not before this.
    Pause(Timestamp),
}

impl Core {
    /// When a project will be looked at for this automation. `None` while that goes on.
    pub fn next_look(&self, automation: &Automation, project: ProjectId) -> Option<Timestamp> {
        let look = match self.errands.looks.get(&project) {
            Some(Look::UnderWay(_)) => return None,
            Some(Look::Pause(end)) => *end,
            None => Timestamp::MIN,
        };
        Some(look.max(retry_at(automation)))
    }

    /// Asks GitHub about every project whose turn it is and that an automation watches.
    pub fn look_at_github(&mut self) {
        let now = self.now();
        let mut wanted = HashMap::<ProjectId, Vec<AutomationId>>::new();
        for automation in self.ready_automations() {
            if let Wake::On(watch) = &automation.plan.wake
                && retry_at(automation) <= now
            {
                wanted.entry(watch.project).or_default().push(automation.id);
            }
        }
        for (project, automations) in wanted {
            match self.errands.looks.get(&project) {
                Some(Look::UnderWay(_)) => continue,
                Some(Look::Pause(end)) if *end > now => continue,
                _ => {}
            }
            let folder = match self.trusted(project) {
                Ok(folder) => folder,
                Err(failure) => {
                    self.saw_nothing(&automations, &failure, None);
                    continue;
                }
            };
            let mut since = now;
            let mut kinds = BTreeSet::<EventKind>::new();
            for automation in automations.iter().flat_map(|it| self.automation(*it)) {
                since = since.min(automation.settled);
                if let Wake::On(watch) = &automation.plan.wake {
                    kinds.extend(&watch.events);
                }
            }
            let errand = Errand::new(now);
            let cancel = errand.cancel.clone();
            let look = Look::UnderWay(errand);
            self.errands.looks.insert(project, look);
            let git = self.git(cancel);
            self.in_background(
                move || GitHub::new(git).events(&folder, &kinds, since),
                move |core, news| {
                    let looks = &mut core.errands.looks;
                    looks.insert(project, Look::Pause(now + PAUSE));
                    core.looked(&automations, news);
                },
            );
        }
    }

    /// The pull requests that are open as far as mia knows, by worker, and when to look at each.
    /// `None` while that goes on.
    fn open_pull_requests(&self) -> impl Iterator<Item = (SessionId, &str, Option<Timestamp>)> {
        let sessions = self.ledger.workbench().sessions.iter();
        sessions.filter_map(|session| {
            let landing = session.landing.as_ref()?;
            let is_open = landing.state == LandingState::Decided(Fate::Proposed);
            let pull_request = landing.pull_request.as_ref().filter(|_| is_open)?;
            let due = match self.errands.pull_requests.get(&session.id) {
                Some(Look::UnderWay(_)) => None,
                Some(Look::Pause(end)) => Some(*end),
                None => Some(Timestamp::MIN),
            };
            Some((session.id, &*pull_request.url, due))
        })
    }

    pub fn next_look_at_pull_requests(&self) -> Option<Timestamp> {
        self.open_pull_requests().filter_map(|(.., due)| due).min()
    }

    /// Asks GitHub how every pull request is doing whose turn it is.
    pub fn look_at_pull_requests(&mut self) {
        if self.quitting {
            return;
        }
        let now = self.now();
        let due: Vec<_> = self
            .open_pull_requests()
            .filter(|(.., due)| due.is_some_and(|due| due <= now))
            .map(|(worker, url, _)| (worker, url.to_owned()))
            .collect();
        for (worker, url) in due {
            let errand = Errand::new(now);
            let git = self.git(errand.cancel.clone());
            let look = Look::UnderWay(errand);
            self.errands.pull_requests.insert(worker, look);
            self.in_background(
                move || GitHub::new(git).pull_request(&url),
                move |core, seen| {
                    let end = match &seen {
                        Err(Error::Limited { until }) => *until,
                        _ => now + PAUSE,
                    };
                    let looks = &mut core.errands.pull_requests;
                    looks.insert(worker, Look::Pause(end));
                    // Whatever went wrong, the next look may tell.
                    if let Ok(pull_request) = seen
                        && !core.quitting
                    {
                        core.have_heard_of(worker, pull_request);
                    }
                },
            );
        }
    }

    /// GitHub has said what is new for these automations.
    fn looked(&mut self, automations: &[AutomationId], news: Result<News, Error>) {
        if self.quitting {
            return;
        }
        match news {
            Ok(news) => {
                for automation in automations {
                    self.sees(*automation, &news);
                }
            }
            Err(error) => {
                let retry_at = match error {
                    Error::Limited { until } => Some(until),
                    _ => None,
                };
                let failure = match error {
                    Error::NotInstalled(program) => Failure::NotInstalled(program.into()),
                    Error::SignedOut => Failure::SignedOut,
                    error => Failure::GitHub(error.to_string()),
                };
                self.saw_nothing(automations, &failure, retry_at);
            }
        }
    }

    /// Wakes the bot of an automation if there is something in the news for it.
    fn sees(&mut self, id: AutomationId, news: &News) {
        let now = self.now();
        // Whoever was paused or started by hand in the meantime sees it the next time.
        let known = self.ready_automations().find(|it| it.id == id);
        let Some(mut automation) = known.cloned() else {
            return;
        };
        let events = automation.take(&news.events, news.at);
        if !events.is_empty() && (self.has_no_tokens_left(id) || self.runs_too_often(id)) {
            return;
        }
        if self.automation(id) != Ok(&automation)
            && let Ok(known) = self.edit(id)
        {
            *known = automation;
        }
        if !events.is_empty() {
            self.begin(Run {
                events,
                ..Run::new(id, now)
            });
        }
    }

    /// These automations could not see what has happened.
    fn saw_nothing(
        &mut self,
        automations: &[AutomationId],
        failure: &Failure,
        retry_at: Option<Timestamp>,
    ) {
        let now = self.now();
        for automation in automations {
            if let Ok(automation) = self.edit(*automation) {
                automation.fail(failure.clone(), retry_at, now);
            }
        }
    }
}

/// Before this an automation is left alone.
fn retry_at(automation: &Automation) -> Timestamp {
    let setback = automation.setback.as_ref();
    setback.map_or(Timestamp::MIN, |setback| setback.retry_at)
}
