use std::collections::{BTreeMap, BTreeSet};

use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};

use crate::{
    AutomationId, Detail, EventKind, GitHubEvent, Obstacle, Outcome, ProjectId, Schedule,
    SessionId, Space,
};

/// A rule that wakes a bot in one of its spaces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: AutomationId,
    pub space: Space,
    #[serde(flatten)]
    pub plan: Plan,
    #[serde(default)]
    pub planned_by: Planner,
    pub paused: bool,
    /// Whatever was due or has happened up to this moment is dealt with.
    pub settled: Timestamp,
    /// Events that have happened since then and are dealt with too, by their ids.
    #[serde(default)]
    pub seen: BTreeMap<String, Timestamp>,
    /// The latest one.
    #[serde(default)]
    pub run: Option<Run>,
    /// `None` as long as all goes well.
    #[serde(default)]
    pub setback: Option<Setback>,
}

/// What an automation has its bot do, and when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub name: String,
    pub wake: Wake,
    pub instructions: String,
    pub run_in: RunIn,
    pub precheck: Option<Precheck>,
}

/// Who has written a plan. What a bot plans for itself is not the user's word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Planner {
    #[default]
    User,
    Bot,
}

/// What wakes the bot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Wake {
    At {
        schedule: Schedule,
        /// A run missed while mia was not running is made up for within this time.
        grace: SignedDuration,
    },
    On(Watch),
}

/// Which events on GitHub wake the bot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watch {
    /// The project whose repository is watched.
    pub project: ProjectId,
    pub events: BTreeSet<EventKind>,
    /// Only what has this label.
    #[serde(default)]
    pub label: Option<String>,
    /// Only this issue or pull request.
    #[serde(default)]
    pub number: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunIn {
    #[default]
    Home,
    NewSession,
}

/// Has to succeed before a run begins by itself. Only the user can set one, because mia runs it
/// without asking anyone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Precheck {
    /// For the shell.
    pub command: String,
    /// Where it runs.
    pub project: ProjectId,
}

/// One time an automation was due or started by hand. The start tells its runs apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub automation: AutomationId,
    pub at: Timestamp,
    #[serde(default)]
    pub by_hand: bool,
    /// What has woken the bot, unless it was the time or the user.
    #[serde(default)]
    pub events: Vec<GitHubEvent>,
    /// When the bot was woken.
    #[serde(default)]
    pub started: Option<Timestamp>,
    /// How long the bot was at it.
    #[serde(default)]
    pub took: Option<SignedDuration>,
    /// How the last thing begins that the bot said in it.
    #[serde(default)]
    pub said: Option<String>,
    pub result: RunResult,
}

/// What has come of a run so far.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RunResult {
    /// The precheck is running.
    Checking,
    /// It begins as soon as the agent of this session is free.
    Waiting(SessionId),
    /// The bot was woken in this session.
    Started(SessionId),
    Ended {
        session: SessionId,
        outcome: Outcome,
    },
    /// Nobody was there at the planned time, and it is too late to make up for it.
    Missed,
    /// The precheck did not succeed.
    Skipped,
    /// The bot was not woken.
    Failed(Failure),
}

/// Why an automation could not do what it is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Failure {
    #[error("the project is no longer in mia")]
    NoProject,
    #[error("the user has not trusted the project")]
    NotTrusted,
    /// In the system's words.
    #[error("the precheck cannot be run: {0}")]
    Precheck(String),
    #[error("the precheck took too long")]
    PrecheckTimedOut,
    #[error("the agent cannot be started: {0}")]
    NotStarted(Obstacle),
    /// In the agent's words.
    #[error("the agent failed: {0}")]
    Turn(String),
    #[error("`{0}` is not installed")]
    NotInstalled(String),
    #[error("nobody is signed in to `gh`")]
    SignedOut,
    /// In the words of `gh`.
    #[error("GitHub cannot be asked: {0}")]
    GitHub(String),
    /// The number is how often that may be.
    #[error("it has run {0} times within a day")]
    TooOften(u32),
    #[error("the bot has used up its tokens for today")]
    NoTokensLeft,
}

/// What keeps an automation from doing what it is for, until it succeeds again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setback {
    pub failure: Failure,
    /// When it failed for the first time.
    pub since: Timestamp,
    /// How often it has failed since then.
    pub times: u32,
    /// Until then it is left alone.
    pub retry_at: Timestamp,
}

/// The most events that wake a bot together. Others follow when it is done with these.
const EVENTS_AT_ONCE: usize = 20;

/// How long after it happened GitHub may still come up with an event.
const LATE: SignedDuration = SignedDuration::from_hours(1);

/// How long an automation is left alone after it failed for the first time. Each further failure
/// doubles that.
const FIRST_PAUSE: SignedDuration = SignedDuration::from_mins(1);
const LONGEST_PAUSE: SignedDuration = SignedDuration::from_hours(6);

/// To look whether GitHub can be reached again costs nothing.
const LONGEST_BLINDNESS: SignedDuration = SignedDuration::from_mins(15);

/// After so many times in a row, about a quarter of an hour, it is no hiccup of the network.
const HICCUPS: u32 = 5;

impl Automation {
    /// An automation that begins with what is due or happens from `now` on.
    pub fn new(
        id: AutomationId,
        space: Space,
        plan: Plan,
        planned_by: Planner,
        now: Timestamp,
    ) -> Self {
        Self {
            id,
            space,
            plan,
            planned_by,
            paused: false,
            settled: now,
            seen: BTreeMap::new(),
            run: None,
            setback: None,
        }
    }

    /// Goes on with another plan, as if nothing had gone wrong before.
    pub fn follow(&mut self, plan: Plan, planned_by: Planner, now: Timestamp) {
        if self.plan.wake != plan.wake {
            self.settled = now;
        }
        self.plan = plan;
        self.planned_by = planned_by;
        self.setback = None;
    }

    /// What is due or happens while an automation is paused is not made up for.
    pub fn pause(&mut self, paused: bool, now: Timestamp) {
        if self.paused && !paused {
            self.settled = now;
        }
        self.paused = paused;
        self.setback = None;
    }

    /// Whether a run is not over yet. No other one begins before.
    pub fn is_running(&self) -> bool {
        self.run.as_ref().is_some_and(|run| !run.is_over())
    }

    /// Whether a run that has not begun yet is no longer worth beginning.
    pub fn is_late(&self, now: Timestamp) -> bool {
        match (&self.plan.wake, &self.run) {
            (Wake::At { grace, .. }, Some(run)) => run.at < Schedule::acceptable(now, *grace),
            _ => false,
        }
    }

    /// Takes note of how far a run has come.
    pub fn note(&mut self, run: Run, now: Timestamp) {
        match &run.result {
            RunResult::Failed(failure) => self.fail(failure.clone(), None, now),
            RunResult::Ended {
                outcome: Outcome::Failed { reason, retry_at },
                ..
            } => self.fail(Failure::Turn(reason.clone()), *retry_at, now),
            RunResult::Skipped
            | RunResult::Ended {
                outcome: Outcome::Completed,
                ..
            } => self.setback = None,
            _ => {}
        }
        self.run = Some(run);
    }

    /// The next time it is planned to run. Nobody knows that of one that waits for events.
    pub fn next_run(&self, zone: &TimeZone) -> Option<Timestamp> {
        self.next_runs(zone).next()
    }

    /// The next time, the one after that, and so on.
    pub fn next_runs(&self, zone: &TimeZone) -> impl Iterator<Item = Timestamp> {
        let schedule = match &self.plan.wake {
            Wake::At { schedule, .. } if !self.paused => Some(schedule),
            _ => None,
        };
        let next = move |after| schedule?.next_after(after, zone);
        std::iter::successors(next(self.settled), move |run| next(*run))
    }

    /// Whether it has a run that is not over, or may begin one by itself.
    pub fn may_run(&self) -> bool {
        let waits_for_events = matches!(self.plan.wake, Wake::On(_)) && !self.paused;
        // Whether there is a next time is the same in every zone.
        self.is_running() || waits_for_events || self.next_run(&TimeZone::UTC).is_some()
    }

    /// Which of these events wake the bot now. None of them will do so again.
    ///
    /// `until` is the time at GitHub when it was asked for everything since `settled`.
    pub fn take(&mut self, events: &[GitHubEvent], until: Timestamp) -> Vec<GitHubEvent> {
        let Wake::On(watch) = &self.plan.wake else {
            return Vec::new();
        };
        let is_new = |event: &&GitHubEvent| {
            event.at >= self.settled && !self.seen.contains_key(&event.id) && watch.wants(event)
        };
        let mut new: Vec<_> = events.iter().filter(is_new).cloned().collect();
        new.sort_by_key(|event| event.at);
        let mut until = until;
        if new.len() > EVENTS_AT_ONCE {
            new.truncate(EVENTS_AT_ONCE);
            until = until.min(new[EVENTS_AT_ONCE - 1].at);
        }
        let seen = new.iter().map(|event| (event.id.clone(), event.at));
        self.seen.extend(seen);
        // Whoever keeps this would have to save it after every look, so mostly it stays the same.
        if !new.is_empty() || until - LATE >= self.settled + LATE {
            self.settled = self.settled.max(until - LATE);
            self.seen.retain(|_, at| *at >= self.settled);
        }
        if self
            .setback
            .as_ref()
            .is_some_and(|it| it.failure.is_blindness())
        {
            self.setback = None;
        }
        new
    }

    /// Takes note that something went wrong. What is planned until it is tried again is given up.
    pub fn fail(&mut self, failure: Failure, retry_at: Option<Timestamp>, now: Timestamp) {
        let (since, before) = match &self.setback {
            Some(setback) => (setback.since, setback.times),
            None => (now, 0),
        };
        let pause = FIRST_PAUSE * 2_i32.pow(before.min(9));
        let longest = match failure.is_blindness() {
            true => LONGEST_BLINDNESS,
            false => LONGEST_PAUSE,
        };
        let retry_at = retry_at.unwrap_or(now).max(now + pause.min(longest));
        if let Wake::At { .. } = self.plan.wake {
            self.settled = self.settled.max(retry_at);
        }
        self.setback = Some(Setback {
            failure,
            since,
            times: before + 1,
            retry_at,
        });
    }

    /// The setback that the user has to hear of from the automation. What went wrong in the
    /// bot's Home is told there.
    pub fn complaint(&self) -> Option<&Setback> {
        self.setback.as_ref().filter(|it| match it.failure {
            _ if self.paused => false,
            Failure::GitHub(_) => it.times >= HICCUPS,
            Failure::NotStarted(_) | Failure::Turn(_) => self.plan.run_in == RunIn::NewSession,
            _ => true,
        })
    }
}

impl Plan {
    /// The projects without which it cannot be carried out.
    pub fn projects(&self) -> impl Iterator<Item = ProjectId> {
        let watched = match &self.wake {
            Wake::On(watch) => Some(watch.project),
            Wake::At { .. } => None,
        };
        let checked = self.precheck.as_ref().map(|precheck| precheck.project);
        watched.into_iter().chain(checked)
    }
}

impl Failure {
    /// Whether it was about seeing what happens, and not about what the bot makes of it.
    fn is_blindness(&self) -> bool {
        match self {
            Self::NoProject
            | Self::NotTrusted
            | Self::NotInstalled(_)
            | Self::SignedOut
            | Self::GitHub(_)
            | Self::TooOften(_)
            | Self::NoTokensLeft => true,
            Self::Precheck(_) | Self::PrecheckTimedOut | Self::NotStarted(_) | Self::Turn(_) => {
                false
            }
        }
    }
}

impl Run {
    /// A run that nobody has asked for, before anything has come of it.
    pub fn new(automation: AutomationId, at: Timestamp) -> Self {
        Self {
            automation,
            at,
            by_hand: false,
            events: Vec::new(),
            started: None,
            took: None,
            said: None,
            result: RunResult::Checking,
        }
    }

    /// The same run once this has come of it. Of one that was cut off, nobody knows for certain
    /// when it ended.
    pub fn turned(self, result: RunResult, now: Timestamp) -> Self {
        let outcome = match &result {
            RunResult::Ended { outcome, .. } => Some(outcome),
            _ => None,
        };
        let is_known = outcome.is_some_and(|outcome| *outcome != Outcome::Interrupted);
        Self {
            started: match result {
                RunResult::Started(_) => Some(now),
                _ => self.started,
            },
            took: (self.started.filter(|_| is_known)).map(|started| now.duration_since(started)),
            result,
            ..self
        }
    }

    pub fn is_over(&self) -> bool {
        match self.result {
            RunResult::Checking | RunResult::Waiting(_) | RunResult::Started(_) => false,
            RunResult::Ended { .. }
            | RunResult::Missed
            | RunResult::Skipped
            | RunResult::Failed(_) => true,
        }
    }

    /// The session in which the bot is, was or will be woken.
    pub fn session(&self) -> Option<SessionId> {
        match self.result {
            RunResult::Waiting(session)
            | RunResult::Started(session)
            | RunResult::Ended { session, .. } => Some(session),
            _ => None,
        }
    }
}

impl Watch {
    pub fn wants(&self, event: &GitHubEvent) -> bool {
        // Bots speak as the user, so they would answer themselves without end.
        let is_own_voice = event.by_user && event.kind.is_talk();
        let has = |label: &String| match &event.detail {
            Some(Detail::Label(new)) => is_same_label(new, label),
            _ => event.labels.iter().any(|it| is_same_label(it, label)),
        };
        self.events.contains(&event.kind)
            && self.number.is_none_or(|number| number == event.number)
            && self.label.as_ref().is_none_or(has)
            && !is_own_voice
    }
}

/// GitHub does not tell `Bug` and `bug` apart.
fn is_same_label(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(60 * minute).unwrap()
    }

    fn watch(events: &[EventKind]) -> Watch {
        Watch {
            project: Uuid::from_u128(1).into(),
            events: events.iter().copied().collect(),
            label: None,
            number: None,
        }
    }

    fn automation(wake: Wake) -> Automation {
        let plan = Plan {
            name: "Reviews".into(),
            wake,
            instructions: "Look at it.".into(),
            run_in: RunIn::Home,
            precheck: None,
        };
        let space = Space::without_project(Uuid::from_u128(2).into());
        Automation::new(
            Uuid::from_u128(1).into(),
            space,
            plan,
            Planner::User,
            at(1000),
        )
    }

    fn every(minutes: u32) -> Automation {
        automation(Wake::At {
            schedule: Schedule::Every { minutes },
            grace: SignedDuration::ZERO,
        })
    }

    fn event(kind: EventKind, minute: i64) -> GitHubEvent {
        GitHubEvent {
            id: format!("{kind:?} {minute}"),
            at: at(minute),
            kind,
            number: 7,
            title: "Decode faster".into(),
            url: "https://github.com/o/r/pull/7".into(),
            labels: vec!["Bug".into()],
            by: Some("octocat".into()),
            standing: None,
            by_user: false,
            detail: None,
            text: String::new(),
        }
    }

    fn minutes(events: &[GitHubEvent]) -> Vec<i64> {
        events.iter().map(|it| it.at.as_second() / 60).collect()
    }

    use EventKind::*;

    #[test]
    fn an_event_wakes_the_bot_once() {
        let mut automation = automation(Wake::On(watch(&[PullRequestOpened])));
        let before = event(PullRequestOpened, 999);
        let first = event(PullRequestOpened, 1001);
        let events = [first.clone(), before.clone()];
        assert_eq!(minutes(&automation.take(&events, at(1002))), [1001]);

        // GitHub shows the same again for a while, and comes up late with an older one.
        let late = event(PullRequestOpened, 1000);
        let events = [first.clone(), late.clone(), before.clone()];
        assert_eq!(minutes(&automation.take(&events, at(1003))), [1000]);
        assert_eq!(automation.take(&events, at(1119)), []);
        assert_eq!((automation.settled, automation.seen.len()), (at(1000), 2));
        // After two hours it is neither asked for them nor remembers them.
        assert_eq!(automation.take(&events, at(1120)), []);
        assert_eq!(automation.settled, at(1060));
        assert_eq!(automation.seen, BTreeMap::new());
        assert_eq!(automation.take(&events, at(1121)), []);
    }

    #[test]
    fn many_events_come_in_portions_and_none_is_lost() {
        let mut automation = automation(Wake::On(watch(&[IssueOpened])));
        let events: Vec<_> = (0..45).map(|n| event(IssueOpened, 1200 - n)).collect();
        let mut woken = Vec::new();
        for portion in [20, 20, 5, 0] {
            let new = automation.take(&events, at(2000));
            assert_eq!(new.len(), portion);
            woken.extend(minutes(&new));
        }
        assert_eq!(woken, (1156..=1200).collect::<Vec<_>>());
    }

    #[test]
    fn a_watch_picks_what_it_was_told_to() {
        let mut watch = watch(&[PullRequestOpened, IssueLabeled]);
        assert!(watch.wants(&event(PullRequestOpened, 1)));
        assert!(!watch.wants(&event(PullRequestClosed, 1)));

        watch.number = Some(8);
        assert!(!watch.wants(&event(PullRequestOpened, 1)));
        watch.number = Some(7);
        assert!(watch.wants(&event(PullRequestOpened, 1)));

        watch.label = Some("bug".into());
        assert!(watch.wants(&event(PullRequestOpened, 1)));
        // It had this label before, and has got another one now.
        let mut labeled = event(IssueLabeled, 1);
        labeled.detail = Some(Detail::Label("urgent".into()));
        assert!(!watch.wants(&labeled));
        labeled.detail = Some(Detail::Label("BUG".into()));
        assert!(watch.wants(&labeled));
        watch.label = Some("urgent".into());
        assert!(!watch.wants(&event(PullRequestOpened, 1)));
    }

    #[test]
    fn what_the_user_says_on_github_does_not_wake_a_bot_that_speaks_as_the_user() {
        let watch = watch(&EventKind::ALL);
        let ignored = EventKind::ALL.into_iter().filter(|kind| {
            let mut own = event(*kind, 1);
            own.by_user = true;
            !watch.wants(&own)
        });
        assert_eq!(
            ignored.collect::<Vec<_>>(),
            [PullRequestReviewed, PullRequestCommented, IssueCommented]
        );
    }

    #[test]
    fn one_run_follows_another_for_as_long_as_it_is_not_paused() {
        let mut automation = every(90);
        let next = |automation: &Automation| -> Vec<_> {
            automation.next_runs(&TimeZone::UTC).take(3).collect()
        };
        let first = automation.next_run(&TimeZone::UTC).unwrap();
        let later = [90, 180].map(|minutes| first + SignedDuration::from_mins(minutes));
        assert_eq!(next(&automation), [first, later[0], later[1]]);
        automation.pause(true, at(1000));
        assert_eq!(next(&automation), []);
        automation.pause(false, at(1000));
        automation.plan.wake = Wake::On(watch(&[IssueOpened]));
        assert_eq!(next(&automation), []);
    }

    #[test]
    fn a_failing_automation_backs_off_and_remembers_since_when() {
        let mut automation = every(1);
        let mut pauses = Vec::new();
        let mut now = at(2000);
        for _ in 0..11 {
            automation.fail(Failure::Turn("500".into()), None, now);
            let setback = automation.setback.as_ref().unwrap();
            pauses.push((setback.retry_at - now).as_mins());
            assert_eq!(setback.since, at(2000));
            assert_eq!(automation.settled, setback.retry_at);
            now = setback.retry_at;
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 64, 128, 256, 360, 360]);
        assert_eq!(automation.setback.as_ref().unwrap().times, 11);

        // The agent knows better when it is worth trying again.
        let mut automation = every(1);
        automation.fail(Failure::Turn("429".into()), Some(at(2300)), at(2000));
        let next = automation.next_run(&TimeZone::UTC);
        assert_eq!(next, Some(at(2301)));
    }

    #[test]
    fn events_are_not_given_up_while_an_automation_backs_off() {
        let mut automation = automation(Wake::On(watch(&[IssueOpened])));
        automation.fail(Failure::SignedOut, None, at(1010));
        assert_eq!(automation.settled, at(1000));
        let events = [event(IssueOpened, 1005)];
        assert_eq!(minutes(&automation.take(&events, at(1020))), [1005]);
    }

    #[test]
    fn a_hiccup_of_the_network_is_no_reason_to_bother_the_user() {
        let mut automation = automation(Wake::On(watch(&[IssueOpened])));
        let mut now = at(1010);
        let mut told = Vec::new();
        for _ in 0..7 {
            automation.fail(Failure::GitHub("no route".into()), None, now);
            let retry_at = automation.setback.as_ref().unwrap().retry_at;
            let pause = (retry_at - now).as_mins();
            told.push((pause, automation.complaint().is_some()));
            now = retry_at;
        }
        assert_eq!(told[..4], [(1, false), (2, false), (4, false), (8, false)]);
        assert_eq!(told[4..], [(15, true); 3]);
        automation.setback = None;
        automation.fail(Failure::SignedOut, None, at(1010));
        assert!(automation.complaint().is_some());
    }

    #[test]
    fn a_run_takes_as_long_as_its_bot_is_at_it_unless_it_is_cut_off() {
        let session = Uuid::from_u128(3).into();
        // It was due before, and had to wait for its bot.
        let waited = Run::new(Uuid::from_u128(1).into(), at(1000));
        let started = waited
            .turned(RunResult::Waiting(session), at(1001))
            .turned(RunResult::Started(session), at(1005));
        assert_eq!((started.started, started.took), (Some(at(1005)), None));
        let ended = |outcome| {
            let result = RunResult::Ended { session, outcome };
            started.clone().turned(result, at(1012)).took
        };
        let took = at(1012).duration_since(at(1005));
        assert_eq!(ended(Outcome::Completed), Some(took));
        assert_eq!(ended(Outcome::Interrupted), None);
    }

    #[test]
    fn a_run_that_succeeds_ends_the_setback_and_seeing_again_only_that_of_not_seeing() {
        let mut automation = automation(Wake::On(watch(&[IssueOpened])));
        let ended = |outcome| Run {
            result: RunResult::Ended {
                session: Uuid::from_u128(3).into(),
                outcome,
            },
            ..Run::new(Uuid::from_u128(1).into(), at(1001))
        };
        automation.fail(Failure::SignedOut, None, at(1001));
        automation.take(&[], at(1002));
        assert_eq!(automation.setback, None);

        let failed = Outcome::Failed {
            reason: "500".into(),
            retry_at: Some(at(1100)),
        };
        automation.note(ended(failed), at(1003));
        automation.take(&[], at(1004));
        let setback = automation.setback.as_ref().unwrap();
        assert_eq!(setback.failure, Failure::Turn("500".into()));
        assert_eq!(setback.retry_at, at(1100));
        automation.note(ended(Outcome::Interrupted), at(1101));
        assert!(automation.setback.is_some());
        automation.note(ended(Outcome::Completed), at(1102));
        assert_eq!(automation.setback, None);
    }

    #[test]
    fn a_new_plan_begins_anew_and_a_new_text_does_not() {
        let mut automation = every(5);
        automation.fail(Failure::PrecheckTimedOut, None, at(1005));
        let settled = automation.settled;
        let mut plan = automation.plan.clone();
        plan.instructions = "Look twice.".into();
        automation.follow(plan.clone(), Planner::Bot, at(1009));
        assert_eq!((automation.settled, &automation.setback), (settled, &None));

        plan.wake = every(10).plan.wake;
        automation.follow(plan, Planner::User, at(1009));
        assert_eq!(automation.next_run(&TimeZone::UTC), Some(at(1019)));
    }

    #[test]
    fn what_is_due_during_a_pause_is_not_made_up_for() {
        let mut automation = every(10);
        automation.pause(true, at(1005));
        assert_eq!(automation.next_run(&TimeZone::UTC), None);
        automation.pause(false, at(1095));
        assert_eq!(automation.next_run(&TimeZone::UTC), Some(at(1105)));
    }
}
