use jiff::{SignedDuration, Timestamp, civil::Date};
use serde::{Deserialize, Serialize};

use crate::{
    AgentChoice, AutomationId, BotId, Cause, Crash, ItemId, Landing, LandingState, Mode, NoReport,
    PageRequests, Party, PermissionMode, Portrait, ProjectId, Queue, SessionId, Space, Usage,
    Verdict, WishedMission, Worktree,
};

/// One conversation with an agent. It outlives the program that carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub role: Role,
    pub title: String,
    /// That of its space, if that has one.
    pub project: Option<ProjectId>,
    pub agent: AgentChoice,
    pub mode: Mode,
    pub permission: PermissionMode,
    /// The agent's own name for the conversation, needed to resume it.
    pub native_id: Option<String>,
    pub state: SessionState,
    /// When the session came into its state.
    #[serde(default)]
    pub since: Timestamp,
    #[serde(default)]
    pub queue: Queue,
    /// Nothing while the user's own words are all that the agent has worked on.
    #[serde(default)]
    pub cause: Option<Cause>,
    /// What came of a worker's job. Nothing until the job is over.
    #[serde(default)]
    pub verdict: Option<Verdict>,
    /// Where a worker does its job, once it has begun. While nobody works there, it may be gone
    /// from the disk, if there was nothing in it to lose.
    #[serde(default)]
    pub worktree: Option<Worktree>,
    /// What becomes of what a worker has changed. Nothing before its job is over for the first
    /// time, or if it has changed nothing.
    #[serde(default)]
    pub landing: Option<Landing>,
    #[serde(default)]
    pub spent: Spent,
    #[serde(default)]
    pub page_requests: PageRequests,
    /// How the user wants what they said last to be worked on.
    #[serde(default)]
    pub wish: Option<WishedMission>,
    /// When the usage limit ends that its agent has reached with the last turn here.
    #[serde(default)]
    pub limited_until: Option<Timestamp>,
    /// How often in a row a turn has failed after which Mia let the agent try again.
    #[serde(default)]
    pub setbacks: usize,
    /// When the last turn ended that the user did not cut off.
    #[serde(default)]
    pub finished: Option<Timestamp>,
    /// Portrait of the specialist or bot generated for this session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<Portrait>,
    /// Localized position label of the specialist generated for this session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    /// Template identifier from which this session's specialist was generated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// Whether the user has hidden this session from active views without deleting its transcript.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

/// The tokens an agent has used on the last day on which it used any, without what came from a
/// cache.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spent {
    day: Date,
    tokens: u64,
}

/// The full startup text Mia gives an agent when a session starts, and the Mia tools offered to
/// it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInstructions {
    pub text: String,
    pub tools: Vec<String>,
}

impl Spent {
    pub fn add(&mut self, day: Date, usage: &Usage) {
        let tokens = self.on(day) + usage.input + usage.output;
        *self = Self { day, tokens };
    }

    pub fn on(&self, day: Date) -> u64 {
        if self.day == day { self.tokens } else { 0 }
    }
}

/// How long Mia waits before an agent whose turn has failed tries again, each time in a row.
const PAUSES: [SignedDuration; 3] = [
    SignedDuration::from_secs(5),
    SignedDuration::from_secs(30),
    SignedDuration::from_mins(2),
];

impl Session {
    /// A session whose agent has not run yet.
    pub fn new(id: SessionId, role: Role, agent: AgentChoice, now: Timestamp) -> Self {
        Self {
            id,
            role,
            title: String::new(),
            project: role.space().and_then(|space| space.project),
            agent,
            mode: Mode::default(),
            permission: PermissionMode::default(),
            native_id: None,
            state: SessionState::Stopped { interrupted: false },
            since: now,
            queue: Queue::default(),
            cause: None,
            verdict: None,
            worktree: None,
            landing: None,
            spent: Spent::default(),
            page_requests: PageRequests::default(),
            wish: None,
            limited_until: None,
            setbacks: 0,
            finished: None,
            portrait: None,
            position: None,
            template: None,
            archived: false,
        }
    }

    /// It is there for the user to talk with a bot, and nobody has said anything yet.
    pub fn waits_for_first_word(&self) -> bool {
        let rests = self.state == SessionState::Stopped { interrupted: false };
        matches!(self.role, Role::Home(_)) && rests && self.native_id.is_none()
    }

    /// Takes in what the agent has declared.
    pub fn hear(&mut self, signal: Signal, now: Timestamp) {
        if let Signal::Ended(outcome) = &signal {
            self.limited_until = match outcome {
                Outcome::Failed { retry_at, .. } => *retry_at,
                Outcome::Completed | Outcome::Interrupted => None,
            };
            if !matches!(outcome, Outcome::Failed { retry_at: None, .. }) {
                self.setbacks = 0;
            }
            if *outcome != Outcome::Interrupted {
                self.finished = Some(now);
            }
        }
        self.enter(self.state.after(signal), now);
    }

    /// Lets the agent try again soon after a turn that failed for no reason it knows the end of.
    /// Often it is a hiccup of the service behind it. After several in a row it is for the user.
    pub fn try_again(&mut self, now: Timestamp) {
        if let SessionState::Idle(Some(Outcome::Failed { retry_at, .. })) = &mut self.state
            && retry_at.is_none()
            && let Some(pause) = PAUSES.get(self.setbacks)
        {
            *retry_at = Some(now + *pause);
            self.setbacks += 1;
        }
    }

    /// Whether its agent has reached a usage limit whose end is known and still to come.
    pub fn is_at_limit(&self, now: Timestamp) -> bool {
        self.setbacks == 0 && self.state.waits_until(now).is_some()
    }

    /// Why its agent does not get on with the work here any more, if somebody else had better.
    pub fn gives_way(&self, now: Timestamp) -> Option<NoReport> {
        let keeps_failing = self.keeps_failing().then_some(NoReport::KeepsFailing);
        keeps_failing.or_else(|| self.is_at_limit(now).then_some(NoReport::AtLimit))
    }

    /// Whether its turns went on failing until mia [did not let it try again](Self::try_again).
    pub fn keeps_failing(&self) -> bool {
        let has_given_up = matches!(
            self.state,
            SessionState::Idle(Some(Outcome::Failed { retry_at: None, .. }))
        );
        has_given_up || self.verdict == Some(Verdict::Missing(NoReport::KeepsFailing))
    }

    /// The program is gone. What waits in the queue stays there unless it follows on something
    /// that was cut off.
    pub fn program_ended(&mut self, now: Timestamp) {
        self.hear(Signal::Exited, now);
        let interrupted = SessionState::Stopped { interrupted: true };
        if self.state == interrupted || self.queue.is_sent_something() {
            self.queue.program_ended();
        }
    }

    /// When something last happened here, in the eyes of the user. A program that comes and goes
    /// between two turns, such as with mia itself, is nothing of the kind.
    pub fn stirred(&self) -> Timestamp {
        match self.state {
            SessionState::Starting
            | SessionState::Idle(None)
            | SessionState::Stopped { interrupted: false } => self.finished.unwrap_or(self.since),
            _ => self.since,
        }
    }

    /// Comes into a state that mia knows of by itself, such as starting.
    pub fn enter(&mut self, state: SessionState, now: Timestamp) {
        if self.state != state {
            self.state = state;
            self.since = now;
        }
    }

    /// Takes its title from the first thing that was said here, unless it has one.
    pub fn name_after(&mut self, text: &str) {
        if self.title.is_empty() {
            self.rename(text);
        }
    }

    /// Takes its title from a text. Tells whether there is one.
    pub fn rename(&mut self, text: &str) -> bool {
        let Some(title) = title_of(text) else {
            return false;
        };
        self.title = title;
        true
    }

    /// The bot that works or talks here.
    pub fn bot(&self) -> Option<BotId> {
        self.space().map(|space| space.bot)
    }

    /// The space to which this belongs.
    pub fn space(&self) -> Option<Space> {
        self.role.space()
    }

    /// Whether this session works in or belongs to `project`. A projectless Home belongs to none.
    pub fn in_project(&self, project: ProjectId) -> bool {
        match self.role {
            Role::Home(space) => space.project == Some(project),
            _ => {
                self.project == Some(project)
                    || self.space().and_then(|sp| sp.project) == Some(project)
            }
        }
    }

    /// Whether what it changes is in the project's own folder, and not in a copy that it has or has
    /// had to itself.
    pub fn changes_in_place(&self) -> bool {
        self.project.is_some()
            && !self.is_worker()
            && self.worktree.is_none()
            && self.landing.is_none()
    }

    /// Whether there is a place where its changes can be looked through.
    pub fn has_place_for_changes(&self) -> bool {
        self.worktree.is_some() || self.changes_in_place()
    }

    pub fn is_home(&self) -> bool {
        matches!(self.role, Role::Home(_))
    }

    pub fn is_worker(&self) -> bool {
        matches!(self.role, Role::Worker { .. })
    }

    /// The item that is worked on here.
    pub fn item(&self) -> Option<ItemId> {
        match self.role {
            Role::Worker { item, .. } => item,
            _ => None,
        }
    }

    /// The session that spawned this worker, if recorded.
    pub fn parent(&self) -> Option<SessionId> {
        match self.role {
            Role::Worker { parent, .. } => parent,
            _ => None,
        }
    }

    /// Whether a worker still owes its bot a report.
    pub fn has_open_job(&self) -> bool {
        self.is_worker() && self.verdict.is_none()
    }

    /// Whether the user has to say what becomes of a worker's changes.
    pub fn is_undecided(&self) -> bool {
        let landing = self.landing.as_ref();
        landing.is_some_and(|landing| landing.state == LandingState::Undecided)
    }

    /// Whoever sends messages from here.
    pub fn speaks_for(&self) -> Option<Party> {
        match self.role {
            Role::Home(_) | Role::Run { .. } => Some(Party::Session(self.id)),
            Role::Worker { .. } => Some(Party::Worker(self.id)),
            Role::Direct => None,
        }
    }

    /// Whether the end of mia has cut off a worker's job. It goes on when it is resumed.
    pub fn is_cut_off(&self) -> bool {
        self.has_open_job() && self.state == SessionState::Stopped { interrupted: true }
    }

    /// Whose direct messages arrive here. A space's primary Home also receives space-level
    /// `Party::Bot` mail through [`Workbench::receives`](crate::Workbench::receives).
    pub fn receives_for(&self) -> Option<Party> {
        match self.role {
            Role::Home(_) | Role::Run { .. } => Some(Party::Session(self.id)),
            Role::Worker { .. } => Some(Party::Worker(self.id)),
            Role::Direct => None,
        }
    }
}

/// In characters. More would not fit on any row, and agents have to repeat the titles of workers.
const TITLE_LENGTH: usize = 80;

/// What something is called after a text: by the first line in which there is something.
pub fn title_of(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(match line.char_indices().nth(TITLE_LENGTH) {
        None => line.into(),
        // Whoever reads it sees that there was more.
        Some(_) => line.chars().take(TITLE_LENGTH - 1).chain(['…']).collect(),
    })
}

/// Why a session exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// Where a bot and the user talk. A space may hold several concurrent Homes.
    Home(Space),
    /// One job a bot handed out, in a worktree of its own.
    Worker {
        space: Space,
        item: Option<ItemId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<SessionId>,
    },
    /// Opened by an automation.
    Run {
        space: Space,
        automation: AutomationId,
    },
    /// Opened by the user, with no bot.
    Direct,
}

impl Role {
    pub fn space(self) -> Option<Space> {
        match self {
            Self::Home(space) | Self::Worker { space, .. } | Self::Run { space, .. } => Some(space),
            Self::Direct => None,
        }
    }
}

/// What an agent has declared about itself. Never derived from what it shows or writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    /// The program runs, and may never say more than that.
    Started,
    /// The agent goes on getting ready, after it has asked something.
    Starting,
    /// The agent is ready and has not been given anything to do yet.
    Ready,
    Working,
    Asking(Dialog),
    /// A turn is over.
    Ended(Outcome),
    /// The program is gone.
    Exited,
}

/// What an agent has open for the user to answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dialog {
    /// It wants to use a tool.
    Approval,
    /// It wants to know something.
    Question,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Completed,
    Interrupted,
    Failed {
        /// In the agent's words.
        reason: String,
        /// When it is worth trying again, if the agent knows that, or when Mia lets it. It has
        /// reached a usage limit, for example, and nobody can do anything about it until then.
        #[serde(default)]
        retry_at: Option<Timestamp>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    /// The program is being started, which can take seconds.
    Starting,
    /// The program runs, but should have become ready long ago, or have begun with what it was
    /// given. Nobody knows why it has not. It may show something on its terminal that only the user
    /// can answer.
    Unresponsive,
    /// The program could not be started, and will not be by itself.
    CannotStart(Obstacle),
    /// The program runs, but has not said what it is doing.
    Unknown,
    /// Ready for the next turn. Holds how the last one ended, if there was one.
    Idle(Option<Outcome>),
    Working,
    Asking(Dialog),
    /// No program is running. The session can be resumed.
    Stopped {
        interrupted: bool,
    },
}

/// Why the agent of a session cannot be started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum Obstacle {
    #[error("the project is no longer in mia")]
    NoProject,
    #[error("the user has not trusted the project")]
    NotTrusted,
    #[error("mia does not know the agent `{0}`")]
    UnknownAgent(String),
    #[error("the user has blocked the agent")]
    Blocked,
    #[error("the agent does not have this mode")]
    NoSuchMode,
    #[error("`{0}` is not installed")]
    NotInstalled(String),
    #[error("`{program}` does not run: {reason}")]
    Broken { program: String, reason: String },
    #[error("`{program}` has version {found}, but mia needs {needed}")]
    TooOld {
        program: String,
        found: String,
        needed: String,
    },
    #[error("the keyring has no value for the variable `{0}`")]
    NoSecret(String),
    /// In the system's words.
    #[error("the keyring cannot be used: {0}")]
    NoKeyring(String),
    /// In git's words.
    #[error("there is no worktree for the job: {0}")]
    NoWorktree(String),
    #[error("the agent no longer has the conversation")]
    ConversationLost,
    /// In the agent's words.
    #[error("the agent refused to start: {0}")]
    Refused(String),
    #[error("the agent ended while it was starting: {}", .0.words)]
    Crashed(Crash),
    #[error("the agent did not get ready in time")]
    TimedOut,
    /// In the system's words.
    #[error("the agent could not be started: {0}")]
    Failed(String),
}

impl SessionState {
    /// The state after the agent sent `signal`.
    pub fn after(&self, signal: Signal) -> Self {
        match (signal, self) {
            (Signal::Started, _) => Self::Unknown,
            (Signal::Starting, _) => Self::Starting,
            (Signal::Ready, Self::Idle(last)) => Self::Idle(last.clone()),
            (Signal::Ready, _) => Self::Idle(None),
            (Signal::Working, _) => Self::Working,
            (Signal::Asking(dialog), _) => Self::Asking(dialog),
            (Signal::Ended(outcome), _) => Self::Idle(Some(outcome)),
            (Signal::Exited, Self::Stopped { interrupted }) => Self::Stopped {
                interrupted: *interrupted,
            },
            (Signal::Exited, before) => Self::Stopped {
                interrupted: matches!(
                    before,
                    Self::Working
                        | Self::Asking(_)
                        | Self::Idle(Some(Outcome::Failed {
                            retry_at: Some(_),
                            ..
                        }))
                ),
            },
        }
    }

    /// Whether the agent is in the middle of something, as far as mia knows.
    pub fn is_running(&self) -> bool {
        matches!(
            self,
            Self::Starting | Self::Unresponsive | Self::Unknown | Self::Working | Self::Asking(_)
        )
    }

    /// Whether the agent's program is there, as far as mia knows.
    pub fn has_program(&self) -> bool {
        !matches!(self, Self::Stopped { .. } | Self::CannotStart(_))
    }

    /// Whether the session cannot go on until the user acts.
    pub fn needs_user(&self, now: Timestamp) -> bool {
        match self {
            Self::Asking(_) | Self::Unresponsive | Self::CannotStart(_) => true,
            Self::Idle(Some(Outcome::Failed { .. })) => self.waits_until(now).is_none(),
            _ => false,
        }
    }

    /// The time before which it makes no sense to go on, if that is still to come. Until then the
    /// agent is given nothing.
    pub fn waits_until(&self, now: Timestamp) -> Option<Timestamp> {
        match self {
            Self::Idle(Some(Outcome::Failed { retry_at, .. })) => retry_at.filter(|at| *at > now),
            _ => None,
        }
    }
}

/// Every worker behind the session it works for, as far as that is among them, and whether it
/// stands below one.
pub fn with_workers<'a>(sessions: &[&'a Session]) -> Vec<(&'a Session, bool)> {
    let parent = |session: &Session| match session.role {
        Role::Worker { parent, .. } => {
            parent.filter(|parent| sessions.iter().any(|it| it.id == *parent))
        }
        _ => None,
    };
    let mut ordered = Vec::new();
    let mut next: Vec<_> = sessions
        .iter()
        .rev()
        .filter(|it| parent(it).is_none())
        .collect();
    while let Some(session) = next.pop() {
        ordered.push((*session, parent(session).is_some()));
        let below = sessions.iter().rev();
        next.extend(below.filter(|it| parent(it) == Some(session.id)));
    }
    ordered
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{AgentId, PromptState};

    fn failed() -> Outcome {
        Outcome::Failed {
            reason: "429".into(),
            retry_at: None,
        }
    }

    #[test]
    fn signals_lead_to_the_state_they_declare() {
        use SessionState::*;
        let cases = [
            (Signal::Started, Unknown),
            (Signal::Starting, Starting),
            (Signal::Ready, Idle(None)),
            (Signal::Working, Working),
            (Signal::Asking(Dialog::Approval), Asking(Dialog::Approval)),
            (Signal::Asking(Dialog::Question), Asking(Dialog::Question)),
            (
                Signal::Ended(Outcome::Completed),
                Idle(Some(Outcome::Completed)),
            ),
            (Signal::Ended(failed()), Idle(Some(failed()))),
        ];
        for (signal, expected) in cases {
            for before in [
                Starting,
                Unresponsive,
                Unknown,
                Idle(None),
                Working,
                Asking(Dialog::Approval),
            ] {
                assert_eq!(
                    before.after(signal.clone()),
                    expected,
                    "{before:?} then {signal:?}"
                );
            }
        }
    }

    #[test]
    fn a_program_that_exits_in_the_middle_of_a_turn_was_interrupted() {
        use SessionState::*;
        let cases = [
            (Working, true),
            (Asking(Dialog::Question), true),
            (Idle(Some(Outcome::Completed)), false),
            (Idle(None), false),
            (Unknown, false),
            (Starting, false),
            (Unresponsive, false),
            (Stopped { interrupted: true }, true),
        ];
        for (before, interrupted) in cases {
            assert_eq!(
                before.after(Signal::Exited),
                Stopped { interrupted },
                "{before:?}"
            );
        }
    }

    #[test]
    fn readiness_reported_late_does_not_hide_how_the_last_turn_ended() {
        let ended = SessionState::Idle(Some(failed()));
        assert_eq!(ended.after(Signal::Ready), ended);
    }

    #[test]
    fn a_session_knows_since_when_it_is_in_its_state() {
        let at = |minute: i64| Timestamp::from_second(60 * minute).unwrap();
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let mut session = Session::new(Uuid::from_u128(1).into(), Role::Direct, agent, at(0));
        for (minute, signal, since) in [
            (1, Signal::Working, 1),
            (2, Signal::Working, 1),
            (3, Signal::Ended(Outcome::Completed), 3),
            (4, Signal::Ready, 3),
            (5, Signal::Exited, 5),
        ] {
            session.hear(signal.clone(), at(minute));
            assert_eq!(session.since, at(since), "{signal:?}");
        }
        assert_eq!(session.state, SessionState::Stopped { interrupted: false });
    }

    #[test]
    fn a_session_knows_when_its_last_turn_came_to_an_end_by_itself() {
        let at = |minute: i64| Timestamp::from_second(60 * minute).unwrap();
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let mut session = Session::new(Uuid::from_u128(1).into(), Role::Direct, agent, at(0));
        for (minute, signal, finished) in [
            (1, Signal::Working, None),
            (2, Signal::Ended(Outcome::Completed), Some(at(2))),
            (3, Signal::Exited, Some(at(2))),
            (4, Signal::Working, Some(at(2))),
            (5, Signal::Ended(Outcome::Interrupted), Some(at(2))),
            (6, Signal::Ended(failed()), Some(at(6))),
        ] {
            session.hear(signal.clone(), at(minute));
            assert_eq!(session.finished, finished, "{signal:?}");
        }
    }

    #[test]
    fn a_program_that_comes_and_goes_is_nothing_that_has_happened() {
        let at = |minute: i64| Timestamp::from_second(60 * minute).unwrap();
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let mut session = Session::new(Uuid::from_u128(1).into(), Role::Direct, agent, at(0));
        session.hear(Signal::Working, at(1));
        assert_eq!(session.stirred(), at(1));
        session.hear(Signal::Ended(Outcome::Completed), at(2));
        session.hear(Signal::Exited, at(3));
        assert_eq!(session.stirred(), at(2));
        session.enter(SessionState::Starting, at(4));
        assert_eq!(session.stirred(), at(2));
        session.hear(Signal::Ready, at(5));
        assert_eq!(session.stirred(), at(2));
        session.hear(Signal::Working, at(6));
        assert_eq!(session.stirred(), at(6));
        session.hear(Signal::Exited, at(7));
        assert_eq!(session.stirred(), at(7), "that has cut it off");
    }

    #[test]
    fn a_session_is_named_after_the_first_line_said_in_it() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let id = Uuid::from_u128(1).into();
        let mut session = Session::new(id, Role::Direct, agent, Timestamp::UNIX_EPOCH);
        session.name_after(" \n");
        assert_eq!(session.title, "");
        session.name_after("\n  修好解码器 \nIt is slow.");
        assert_eq!(session.title, "修好解码器");
        session.name_after("Thanks");
        assert_eq!(session.title, "修好解码器");

        session.title.clear();
        session.name_after(&"长".repeat(80));
        assert_eq!(session.title, "长".repeat(80));
        session.title.clear();
        session.name_after(&"长".repeat(81));
        assert_eq!(session.title, "长".repeat(79) + "…");
    }

    #[test]
    fn only_what_follows_on_something_cut_off_is_held_when_the_program_ends() {
        use PromptState::*;
        for (state, sent, expected) in [
            (SessionState::Starting, false, [Waiting].as_slice()),
            (SessionState::Idle(None), false, &[Waiting]),
            (SessionState::Idle(None), true, &[Unconfirmed, Held]),
            (SessionState::Working, false, &[Held]),
        ] {
            let agent = AgentChoice {
                agent: AgentId("pi".into()),
                selection: Default::default(),
            };
            let now = Timestamp::UNIX_EPOCH;
            let mut session = Session::new(Uuid::from_u128(1).into(), Role::Direct, agent, now);
            session.enter(state.clone(), now);
            if sent {
                let first = Uuid::from_u128(1).into();
                session.queue.add(first, "Test it".into(), None);
                session.queue.send(first);
            }
            let next = Uuid::from_u128(2).into();
            session.queue.add(next, "Commit it".into(), None);
            session.program_ended(now);
            let prompts = session.queue.prompts().iter();
            let states: Vec<_> = prompts.map(|prompt| prompt.state).collect();
            assert_eq!(states, expected, "{state:?}");
        }
    }

    #[test]
    fn tokens_are_counted_day_by_day() {
        let day = |day| Date::constant(2026, 12, day);
        let usage = Usage {
            input: 100,
            cached: 9000,
            output: 20,
        };
        let mut spent = Spent::default();
        spent.add(day(1), &usage);
        spent.add(day(1), &usage);
        assert_eq!((spent.on(day(1)), spent.on(day(2))), (240, 0));
        spent.add(day(2), &usage);
        assert_eq!((spent.on(day(1)), spent.on(day(2))), (0, 120));
    }

    #[test]
    fn open_dialogs_and_failures_need_the_user() {
        use SessionState::*;
        for state in [
            Asking(Dialog::Approval),
            Asking(Dialog::Question),
            Idle(Some(failed())),
            Unresponsive,
            CannotStart(Obstacle::NotTrusted),
        ] {
            assert!(state.needs_user(Timestamp::UNIX_EPOCH), "{state:?}");
        }
        for state in [
            Starting,
            Unknown,
            Working,
            Idle(None),
            Idle(Some(Outcome::Completed)),
            Idle(Some(Outcome::Interrupted)),
            Stopped { interrupted: true },
        ] {
            assert!(!state.needs_user(Timestamp::UNIX_EPOCH), "{state:?}");
        }
    }

    #[test]
    fn a_failure_that_will_pass_needs_the_user_only_once_its_time_is_over() {
        let at = |minute: i64| Timestamp::from_second(60 * minute).unwrap();
        let state = SessionState::Idle(Some(Outcome::Failed {
            reason: "Usage limit reached".into(),
            retry_at: Some(at(5)),
        }));
        assert_eq!(state.waits_until(at(4)), Some(at(5)));
        assert!(!state.needs_user(at(4)));
        assert_eq!(state.waits_until(at(5)), None);
        assert!(state.needs_user(at(5)));
    }

    #[test]
    fn an_agent_tries_again_a_few_times_after_ever_longer_pauses() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let at = |second: i64| Timestamp::from_second(second).unwrap();
        let mut session = Session::new(Uuid::from_u128(1).into(), Role::Direct, agent, at(0));
        let mut fails = |second| {
            session.hear(Signal::Ended(failed()), at(second));
            session.try_again(at(second));
            assert!(!session.is_at_limit(at(second)));
            let until = session.state.waits_until(at(second));
            (until, session.state.needs_user(at(second)))
        };
        assert_eq!(fails(0), (Some(at(5)), false));
        assert_eq!(fails(10), (Some(at(40)), false));
        assert_eq!(fails(60), (Some(at(180)), false));
        assert_eq!(fails(200), (None, true));

        session.hear(Signal::Ended(Outcome::Completed), at(300));
        session.hear(Signal::Ended(failed()), at(400));
        session.try_again(at(400));
        assert_eq!(session.state.waits_until(at(400)), Some(at(405)));
    }

    #[test]
    fn archived_defaults_to_false_and_round_trips_only_when_true() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let mut session = Session::new(
            Uuid::from_u128(1).into(),
            Role::Direct,
            agent,
            Timestamp::UNIX_EPOCH,
        );
        assert!(!session.archived);

        let unarchived_json = serde_json::to_string(&session).unwrap();
        assert!(
            !unarchived_json.contains("\"archived\""),
            "{unarchived_json}"
        );
        let from_legacy: Session = serde_json::from_str(&unarchived_json).unwrap();
        assert!(!from_legacy.archived);

        session.archived = true;
        let archived_json = serde_json::to_string(&session).unwrap();
        assert!(
            archived_json.contains("\"archived\":true"),
            "{archived_json}"
        );
        let restored: Session = serde_json::from_str(&archived_json).unwrap();
        assert!(restored.archived);
    }

    #[test]
    fn project_membership_distinguishes_project_spaces_from_projectless_homes() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let bot: BotId = Uuid::from_u128(1).into();
        let project: ProjectId = Uuid::from_u128(10).into();
        let other: ProjectId = Uuid::from_u128(11).into();
        let now = Timestamp::UNIX_EPOCH;

        let mut projectless_home = Session::new(
            Uuid::from_u128(1).into(),
            Role::Home(Space::without_project(bot)),
            agent.clone(),
            now,
        );
        projectless_home.project = Some(project);
        assert!(!projectless_home.in_project(project));

        let project_home = Session::new(
            Uuid::from_u128(2).into(),
            Role::Home(Space::in_project(bot, project)),
            agent.clone(),
            now,
        );
        assert!(project_home.in_project(project));
        assert!(!project_home.in_project(other));

        let mut space_worker = Session::new(
            Uuid::from_u128(3).into(),
            Role::Worker {
                space: Space::in_project(bot, project),
                item: None,
                parent: None,
            },
            agent.clone(),
            now,
        );
        space_worker.project = None;
        assert!(space_worker.in_project(project));
        assert!(!space_worker.in_project(other));

        let mut direct = Session::new(Uuid::from_u128(4).into(), Role::Direct, agent, now);
        assert!(!direct.in_project(project));
        direct.project = Some(project);
        assert!(direct.in_project(project));
        assert!(!direct.in_project(other));
    }

    #[test]
    fn worker_parent_defaults_to_none_and_bot_sessions_use_session_parties() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let bot: BotId = Uuid::from_u128(1).into();
        let space = Space::without_project(bot);
        let now = Timestamp::UNIX_EPOCH;

        let legacy_worker_json = serde_json::json!({
            "Worker": { "space": space, "item": null }
        });
        let legacy: Role = serde_json::from_value(legacy_worker_json).unwrap();
        assert_eq!(
            legacy,
            Role::Worker {
                space,
                item: None,
                parent: None,
            }
        );

        let home_id: SessionId = Uuid::from_u128(10).into();
        let run_id: SessionId = Uuid::from_u128(11).into();
        let worker_id: SessionId = Uuid::from_u128(12).into();
        let home = Session::new(home_id, Role::Home(space), agent.clone(), now);
        let run = Session::new(
            run_id,
            Role::Run {
                space,
                automation: Uuid::from_u128(20).into(),
            },
            agent.clone(),
            now,
        );
        let worker = Session::new(
            worker_id,
            Role::Worker {
                space,
                item: None,
                parent: Some(home_id),
            },
            agent,
            now,
        );
        assert!(home.is_home() && !run.is_home() && !worker.is_home());
        assert_eq!(worker.parent(), Some(home_id));
        assert_eq!(home.speaks_for(), Some(Party::Session(home_id)));
        assert_eq!(home.receives_for(), Some(Party::Session(home_id)));
        assert_eq!(run.speaks_for(), Some(Party::Session(run_id)));
        assert_eq!(run.receives_for(), Some(Party::Session(run_id)));
        assert_eq!(worker.speaks_for(), Some(Party::Worker(worker_id)));
        assert_eq!(worker.receives_for(), Some(Party::Worker(worker_id)));
    }

    #[test]
    fn workers_stand_behind_the_session_they_work_for() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let space = Space::without_project(Uuid::nil().into());
        let worker = |id: u128, parent: u128| {
            let role = Role::Worker {
                space,
                item: None,
                parent: Some(Uuid::from_u128(parent).into()),
            };
            let id = Uuid::from_u128(id).into();
            Session::new(id, role, agent.clone(), Timestamp::UNIX_EPOCH)
        };
        // The third one works for somebody who is not among them.
        let sessions = [worker(4, 2), worker(3, 9), worker(2, 3), worker(1, 3)];
        let sessions: Vec<_> = sessions.iter().collect();
        let ordered: Vec<_> = with_workers(&sessions)
            .into_iter()
            .map(|(session, is_below)| (Uuid::from(session.id).as_u128(), is_below))
            .collect();
        assert_eq!(ordered, [(3, false), (2, true), (4, true), (1, true)]);
    }
}
