//! How a session stands at this moment, in one line: what its agent is doing and for how long, or
//! why it does nothing, with the way on if there has to be one.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use mia_domain::{
    Activity, Command, Dialog, Live, Mode, Obstacle, Outcome, ProjectCommand, Retry, Session,
    SessionCommand, SessionState, Sign, ToolKind,
};

use crate::Language;

/// How a session stands at this moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub sign: Sign,
    pub words: String,
    /// Why, if that is known.
    pub reason: Option<String>,
    /// How long it has lasted, or when it goes on.
    pub time: Option<String>,
    /// What the user can do about it, best the first thing.
    pub ways: Vec<(&'static str, Command)>,
}

impl Standing {
    fn new(sign: Sign, words: impl Into<String>) -> Self {
        Self {
            sign,
            words: words.into(),
            reason: None,
            time: None,
            ways: Vec::new(),
        }
    }

    fn time(mut self, time: Option<impl Into<String>>) -> Self {
        self.time = time.map(Into::into);
        self
    }

    fn reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    fn way(mut self, label: &'static str, command: impl Into<Command>) -> Self {
        self.ways.push((label, command.into()));
        self
    }

    /// `retries_in` is how long it takes until the agent asks its model again, if it says so.
    /// `None` if there is nothing to say beyond what was said.
    pub fn of(
        session: &Session,
        live: &Live,
        retries_in: Option<Duration>,
        now: Timestamp,
        zone: &TimeZone,
        l: Language,
    ) -> Option<Self> {
        let id = session.id;
        if let Some(retry) = &live.retrying {
            let left = retries_in.map(|left| left.as_secs_f32().ceil() as u64);
            let left = left.map(|seconds| l.in_seconds(seconds));
            let words = l.cannot_reach_model(&retry.reason);
            let retry = Self::new(Sign::Waiting, words).reason(l.attempt_at(retry));
            return Some(retry.time(left));
        }
        let go_on = SessionCommand::Say {
            session: id,
            words: l.go_on().into(),
            steer: false,
        };
        if let Some(until) = session.state.waits_until(now) {
            if !session.is_at_limit(now) {
                return Some(Self::new(Sign::Waiting, l.tries_again_soon()).way(l.go_on(), go_on));
            }
            let left = l.left(until.duration_since(now));
            let words = l.limit_lasts_until(&l.soon(until, now, zone), &left);
            return Some(Self::new(Sign::Waiting, words));
        }
        let lasts = now.duration_since(session.since);
        let time = l.lasted(lasts);
        Some(match &session.state {
            SessionState::Working => {
                let activity = live.activity();
                let words = activity.map_or_else(|| l.working().into(), |it| l.activity(&it));
                Self::new(Sign::AtWork, words).time(time)
            }
            SessionState::Starting => {
                let starts = Self::new(Sign::AtWork, l.starting()).time(time);
                match lasts < SignedDuration::from_mins(1) {
                    true => starts,
                    false => starts.way(l.stop_agent(), SessionCommand::Stop(id)),
                }
            }
            SessionState::Unresponsive => {
                Self::new(Sign::NeedsYou, l.agent_does_not_respond()).reason(l.it_may_be_asking())
            }
            SessionState::Unknown => Self::new(Sign::Unknown, l.the_agent_gives_no_signal()),
            // What it asks is told below this line, unless the agent does not say what that is.
            SessionState::Asking(_) if !live.inquiries.is_empty() => return None,
            SessionState::Asking(dialog) => {
                let words = match dialog {
                    Dialog::Approval => l.waits_for_your_approval(),
                    Dialog::Question => l.waits_for_your_answer(),
                };
                Self::new(Sign::NeedsYou, words)
            }
            SessionState::Idle(Some(Outcome::Failed { .. })) => {
                Self::new(Sign::Failed, l.turn_has_failed()).way(l.go_on(), go_on)
            }
            SessionState::CannotStart(obstacle) => {
                let standing = Self::new(Sign::Failed, l.cannot_start());
                let standing = standing.reason(l.obstacle(obstacle));
                let again = SessionCommand::Resume(id);
                let anew = SessionCommand::BeginAnew(id);
                match (obstacle, session.project) {
                    (Obstacle::NotTrusted, Some(project)) => {
                        let trusted = true;
                        let trust = ProjectCommand::Trust { project, trusted };
                        standing.way(l.trust_project(), trust)
                    }
                    (Obstacle::Blocked, _) => standing,
                    (Obstacle::ConversationLost, _) => standing.way(l.begin_anew(), anew),
                    // It may be the old conversation that the agent cannot bear.
                    (Obstacle::Crashed(_), _) if session.native_id.is_some() => {
                        standing.way(l.try_again(), again).way(l.begin_anew(), anew)
                    }
                    _ => standing.way(l.try_again(), again),
                }
            }
            SessionState::Stopped { interrupted: true } => {
                Self::new(Sign::Stopped, l.was_cut_off())
                    .way(l.let_it_go_on(), SessionCommand::Resume(id))
            }
            // In Chat mode it starts as soon as the user says something.
            SessionState::Stopped { .. } if session.mode == Mode::Terminal => {
                Self::new(Sign::Stopped, l.does_not_run())
                    .way(l.start_agent(), SessionCommand::Resume(id))
            }
            SessionState::Idle(_) | SessionState::Stopped { .. } => return None,
        })
    }
}

impl Language {
    /// What an agent is doing right now, in few words.
    pub fn activity(self, activity: &Activity) -> String {
        match activity {
            Activity::Thinking => self.thinking().into(),
            Activity::Writing => self.is_writing().into(),
            Activity::Using(call) => {
                let title = call.title.trim().lines().next().unwrap_or_default();
                self.doing_with(call.kind, title)
            }
        }
    }

    /// What a tool does.
    pub fn doing_with(self, kind: ToolKind, title: &str) -> String {
        match kind {
            ToolKind::Read => self.reading(title),
            ToolKind::Edit => self.changing(title),
            ToolKind::Search => self.searching_for(title),
            ToolKind::Run => self.running(title),
            ToolKind::Fetch => self.opening(title),
            ToolKind::Mia | ToolKind::Other => self.using(title),
        }
    }

    fn attempt_at(self, retry: &Retry) -> String {
        match retry.last {
            Some(last) => self.attempt_of(retry.attempt, last),
            None => self.attempt(retry.attempt),
        }
    }
}
