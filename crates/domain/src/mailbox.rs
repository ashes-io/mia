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
pub enum MailStep {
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
    /// The agent has reached a limit whose end is known, or is about to try again.
    LimitReached,
}

impl Receiver<'_> {
    /// Whether the user would lose what they are typing if the agent got something now.
    pub fn is_typed_to(&self) -> bool {
        self.has_draft && !self.keeps_drafts
    }

    /// `wakes` says whether any waiting message is one that wakes its receiver.
    pub fn next_step(&self, wakes: bool, now: Timestamp) -> MailStep {
        match self.state {
            SessionState::Unknown | SessionState::Unresponsive => {
                MailStep::Hold(Hold::UnknownState)
            }
            SessionState::Starting => MailStep::Hold(Hold::Starting),
            SessionState::CannotStart(_) => MailStep::Hold(Hold::CannotStart),
            SessionState::Working => MailStep::Hold(Hold::Working),
            SessionState::Asking(dialog) => MailStep::Hold(Hold::DialogOpen(*dialog)),
            _ if !wakes => MailStep::Hold(Hold::OnlyNotes),
            SessionState::Stopped { .. } => MailStep::Resume,
            SessionState::Idle(Some(Outcome::Interrupted)) => MailStep::Hold(Hold::StoppedByUser),
            state if state.waits_until(now).is_some() => MailStep::Hold(Hold::LimitReached),
            SessionState::Idle(_) if self.is_typed_to() => MailStep::Hold(Hold::UserIsTyping),
            SessionState::Idle(_) => MailStep::Deliver,
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::Obstacle;

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn step(state: SessionState) -> MailStep {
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
            (Idle(None), MailStep::Deliver),
            (Idle(Some(Outcome::Completed)), MailStep::Deliver),
            (Idle(Some(failed(None))), MailStep::Deliver),
            (Idle(Some(failed(Some(NOW)))), MailStep::Deliver),
            (
                Idle(Some(failed(Some(later)))),
                MailStep::Hold(Hold::LimitReached),
            ),
            (
                Idle(Some(Outcome::Interrupted)),
                MailStep::Hold(Hold::StoppedByUser),
            ),
            (Working, MailStep::Hold(Hold::Working)),
            (
                Asking(Dialog::Approval),
                MailStep::Hold(Hold::DialogOpen(Dialog::Approval)),
            ),
            (
                Asking(Dialog::Question),
                MailStep::Hold(Hold::DialogOpen(Dialog::Question)),
            ),
            (Stopped { interrupted: false }, MailStep::Resume),
            (Stopped { interrupted: true }, MailStep::Resume),
            (Unknown, MailStep::Hold(Hold::UnknownState)),
            (Starting, MailStep::Hold(Hold::Starting)),
            (Unresponsive, MailStep::Hold(Hold::UnknownState)),
            (
                CannotStart(Obstacle::NotTrusted),
                MailStep::Hold(Hold::CannotStart),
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
            assert_eq!(
                receiver.next_step(false, NOW),
                MailStep::Hold(Hold::OnlyNotes)
            );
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
            MailStep::Hold(Hold::UserIsTyping)
        );
        receiver.keeps_drafts = true;
        assert_eq!(receiver.next_step(true, NOW), MailStep::Deliver);
    }
}
