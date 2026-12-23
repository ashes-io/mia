use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    AgentChoice, AutomationId, BotId, ItemId, Mode, Party, PermissionMode, ProjectId, SessionId,
};

/// One conversation with an agent. It outlives the program that carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub role: Role,
    pub title: String,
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
}

impl Session {
    /// Takes in what the agent has declared.
    pub fn hear(&mut self, signal: Signal, now: Timestamp) {
        let state = self.state.after(signal);
        if self.state != state {
            self.state = state;
            self.since = now;
        }
    }

    /// The bot that works or talks here.
    pub fn bot(&self) -> Option<BotId> {
        match self.role {
            Role::Home(bot) | Role::Worker { bot, .. } | Role::Run { bot, .. } => Some(bot),
            Role::Direct => None,
        }
    }

    /// The item that is worked on here.
    pub fn item(&self) -> Option<ItemId> {
        match self.role {
            Role::Worker { item, .. } => item,
            _ => None,
        }
    }

    /// Whose messages arrive here. A bot has its own delivered to its Home.
    pub fn receives_for(&self) -> Option<Party> {
        match self.role {
            Role::Home(bot) => Some(Party::Bot(bot)),
            Role::Worker { .. } => Some(Party::Worker(self.id)),
            Role::Run { .. } | Role::Direct => None,
        }
    }
}

/// Why a session exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// Where a bot and the user talk.
    Home(BotId),
    /// One job a bot handed out, in a worktree of its own.
    Worker { bot: BotId, item: Option<ItemId> },
    /// Opened by an automation.
    Run {
        bot: BotId,
        automation: AutomationId,
    },
    /// Opened by the user, with no bot.
    Direct,
}

/// What an agent has declared about itself. Never derived from what it shows or writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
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
        /// When it is worth trying again, if the agent knows that. It has reached a usage limit,
        /// for example, and nobody can do anything about it until then.
        #[serde(default)]
        retry_at: Option<Timestamp>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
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

impl SessionState {
    /// The state after the agent sent `signal`.
    pub fn after(&self, signal: Signal) -> Self {
        match (signal, self) {
            (Signal::Ready, Self::Idle(last)) => Self::Idle(last.clone()),
            (Signal::Ready, _) => Self::Idle(None),
            (Signal::Working, _) => Self::Working,
            (Signal::Asking(dialog), _) => Self::Asking(dialog),
            (Signal::Ended(outcome), _) => Self::Idle(Some(outcome)),
            (Signal::Exited, Self::Stopped { interrupted }) => Self::Stopped {
                interrupted: *interrupted,
            },
            (Signal::Exited, before) => Self::Stopped {
                interrupted: matches!(before, Self::Working | Self::Asking(_)),
            },
        }
    }

    /// Whether the agent is in the middle of something, as far as mia knows.
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Unknown | Self::Working | Self::Asking(_))
    }

    /// Whether the session cannot go on until the user acts.
    pub fn needs_user(&self, now: Timestamp) -> bool {
        match self {
            Self::Asking(_) => true,
            Self::Idle(Some(Outcome::Failed { .. })) => self.waits_until(now).is_none(),
            _ => false,
        }
    }

    /// The time before which it makes no sense to go on, if that is still to come.
    pub fn waits_until(&self, now: Timestamp) -> Option<Timestamp> {
        match self {
            Self::Idle(Some(Outcome::Failed { retry_at, .. })) => retry_at.filter(|at| *at > now),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::AgentId;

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
            for before in [Unknown, Idle(None), Working, Asking(Dialog::Approval)] {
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
        let mut session = Session {
            id: Uuid::from_u128(1).into(),
            role: Role::Direct,
            title: String::new(),
            project: None,
            agent: AgentChoice {
                agent: AgentId("pi".into()),
                selection: Default::default(),
            },
            mode: Mode::Chat,
            permission: PermissionMode::Ask,
            native_id: None,
            state: SessionState::Unknown,
            since: at(0),
        };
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
    fn open_dialogs_and_failed_turns_need_the_user() {
        use SessionState::*;
        for state in [
            Asking(Dialog::Approval),
            Asking(Dialog::Question),
            Idle(Some(failed())),
        ] {
            assert!(state.needs_user(Timestamp::UNIX_EPOCH), "{state:?}");
        }
        for state in [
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
}
