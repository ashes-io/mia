use serde::{Deserialize, Serialize};

use crate::{AgentChoice, AutomationId, BotId, ItemId, Mode, PermissionMode, ProjectId, SessionId};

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
    Failed { reason: String },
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

    /// Whether the session cannot go on until the user acts.
    pub fn needs_user(&self) -> bool {
        matches!(
            self,
            Self::Asking(_) | Self::Idle(Some(Outcome::Failed { .. }))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed() -> Outcome {
        Outcome::Failed {
            reason: "429".into(),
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
    fn open_dialogs_and_failed_turns_need_the_user() {
        use SessionState::*;
        for state in [
            Asking(Dialog::Approval),
            Asking(Dialog::Question),
            Idle(Some(failed())),
        ] {
            assert!(state.needs_user(), "{state:?}");
        }
        for state in [
            Unknown,
            Working,
            Idle(None),
            Idle(Some(Outcome::Completed)),
            Idle(Some(Outcome::Interrupted)),
            Stopped { interrupted: true },
        ] {
            assert!(!state.needs_user(), "{state:?}");
        }
    }
}
