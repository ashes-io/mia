use jiff::Timestamp;

use crate::{Dialog, Outcome, SessionState};

/// What is known about a session that has mail waiting.
#[derive(Clone, Debug)]
pub struct Receiver<'a> {
    pub state: &'a SessionState,
    /// The user has typed something that is not sent yet.
    pub has_draft: bool,
    /// The agent can take mail without disturbing what the user has typed.
    pub keeps_drafts: bool,
}

/// What to do now with the mail waiting for a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Start a turn with everything that is waiting.
    Deliver,
    /// Start the program again, then deliver.
    Resume,
    Hold(Hold),
}

/// Why mail is kept back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Nothing that waits is worth waking the agent for.
    OnlyNotes,
    Working,
    DialogOpen(Dialog),
    UserIsTyping,
    /// The user stopped the last turn, so only the user starts the next one.
    StoppedByUser,
    /// The agent has not said what it is doing.
    UnknownState,
    Starting,
    /// The user has to see to it first.
    CannotStart,
    /// The agent has reached a limit whose end is known.
    LimitReached,
}

impl Receiver<'_> {
    /// Whether the user would lose what they are typing if the agent got something now.
    pub fn is_typed_to(&self) -> bool {
        self.has_draft && !self.keeps_drafts
    }

    /// `wakes` says whether any waiting message is one that wakes its receiver.
    pub fn next_step(&self, wakes: bool, now: Timestamp) -> Step {
        match self.state {
            SessionState::Unknown => Step::Hold(Hold::UnknownState),
            SessionState::Starting => Step::Hold(Hold::Starting),
            SessionState::CannotStart(_) => Step::Hold(Hold::CannotStart),
            SessionState::Working => Step::Hold(Hold::Working),
            SessionState::Asking(dialog) => Step::Hold(Hold::DialogOpen(*dialog)),
            _ if !wakes => Step::Hold(Hold::OnlyNotes),
            SessionState::Stopped { .. } => Step::Resume,
            SessionState::Idle(Some(Outcome::Interrupted)) => Step::Hold(Hold::StoppedByUser),
            state if state.waits_until(now).is_some() => Step::Hold(Hold::LimitReached),
            SessionState::Idle(_) if self.is_typed_to() => Step::Hold(Hold::UserIsTyping),
            SessionState::Idle(_) => Step::Deliver,
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::Obstacle;

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn step(state: SessionState) -> Step {
        Receiver {
            state: &state,
            has_draft: false,
            keeps_drafts: false,
        }
        .next_step(true, NOW)
    }

    #[test]
    fn mail_is_delivered_only_where_it_does_no_harm() {
        use SessionState::*;
        let failed = |retry_at| Outcome::Failed {
            reason: "500".into(),
            retry_at,
        };
        let later = NOW + SignedDuration::from_mins(5);
        let cases = [
            (Idle(None), Step::Deliver),
            (Idle(Some(Outcome::Completed)), Step::Deliver),
            (Idle(Some(failed(None))), Step::Deliver),
            (Idle(Some(failed(Some(NOW)))), Step::Deliver),
            (
                Idle(Some(failed(Some(later)))),
                Step::Hold(Hold::LimitReached),
            ),
            (
                Idle(Some(Outcome::Interrupted)),
                Step::Hold(Hold::StoppedByUser),
            ),
            (Working, Step::Hold(Hold::Working)),
            (
                Asking(Dialog::Approval),
                Step::Hold(Hold::DialogOpen(Dialog::Approval)),
            ),
            (
                Asking(Dialog::Question),
                Step::Hold(Hold::DialogOpen(Dialog::Question)),
            ),
            (Stopped { interrupted: false }, Step::Resume),
            (Stopped { interrupted: true }, Step::Resume),
            (Unknown, Step::Hold(Hold::UnknownState)),
            (Starting, Step::Hold(Hold::Starting)),
            (
                CannotStart(Obstacle::NotTrusted),
                Step::Hold(Hold::CannotStart),
            ),
        ];
        for (state, expected) in cases {
            assert_eq!(step(state.clone()), expected, "{state:?}");
        }
    }

    #[test]
    fn notes_alone_never_start_a_turn_or_a_program() {
        for state in [
            SessionState::Idle(None),
            SessionState::Stopped { interrupted: false },
        ] {
            let receiver = Receiver {
                state: &state,
                has_draft: false,
                keeps_drafts: true,
            };
            assert_eq!(receiver.next_step(false, NOW), Step::Hold(Hold::OnlyNotes));
        }
    }

    #[test]
    fn a_half_typed_draft_holds_mail_unless_the_agent_keeps_it_safe() {
        let state = SessionState::Idle(None);
        let mut receiver = Receiver {
            state: &state,
            has_draft: true,
            keeps_drafts: false,
        };
        assert_eq!(
            receiver.next_step(true, NOW),
            Step::Hold(Hold::UserIsTyping)
        );
        receiver.keeps_drafts = true;
        assert_eq!(receiver.next_step(true, NOW), Step::Deliver);
    }
}
