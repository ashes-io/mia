use jiff::Timestamp;

use crate::{Outcome, SessionState};

/// How somebody is getting on, as the sign at their picture says. Of several, the greatest is the
/// one that matters most to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Presence {
    /// The user has paused the bot, so nothing runs for it.
    Paused,
    Idle,
    /// It goes on by itself once something outside mia allows it, such as the end of a limit.
    Waiting,
    /// The agent has not said what it is doing.
    Unknown,
    Working,
    Failed,
    NeedsYou,
}

impl Presence {
    pub const ALL: [Self; 7] = [
        Self::Paused,
        Self::Idle,
        Self::Waiting,
        Self::Unknown,
        Self::Working,
        Self::Failed,
        Self::NeedsYou,
    ];

    /// What a session in this state tells.
    pub fn of(state: &SessionState, now: Timestamp) -> Self {
        match state {
            SessionState::Unknown => Self::Unknown,
            SessionState::Starting | SessionState::Working => Self::Working,
            SessionState::Asking(_) | SessionState::Unresponsive => Self::NeedsYou,
            SessionState::CannotStart(_) => Self::Failed,
            SessionState::Idle(Some(Outcome::Failed { .. })) if state.needs_user(now) => {
                Self::Failed
            }
            SessionState::Idle(_) if state.waits_until(now).is_some() => Self::Waiting,
            SessionState::Idle(_) | SessionState::Stopped { .. } => Self::Idle,
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::{Dialog, Obstacle};

    #[test]
    fn presence_is_what_the_session_declared() {
        let now = Timestamp::UNIX_EPOCH;
        let failed = |retry_at| {
            SessionState::Idle(Some(Outcome::Failed {
                reason: "429".into(),
                retry_at,
            }))
        };
        for (state, presence) in [
            (SessionState::Unknown, Presence::Unknown),
            (SessionState::Working, Presence::Working),
            (SessionState::Starting, Presence::Working),
            (
                SessionState::CannotStart(Obstacle::NotTrusted),
                Presence::Failed,
            ),
            (SessionState::Asking(Dialog::Approval), Presence::NeedsYou),
            (SessionState::Asking(Dialog::Question), Presence::NeedsYou),
            (SessionState::Unresponsive, Presence::NeedsYou),
            (failed(None), Presence::Failed),
            (failed(Some(now)), Presence::Failed),
            (
                failed(Some(now + SignedDuration::from_mins(5))),
                Presence::Waiting,
            ),
            (SessionState::Idle(Some(Outcome::Completed)), Presence::Idle),
            (SessionState::Idle(None), Presence::Idle),
            (SessionState::Stopped { interrupted: true }, Presence::Idle),
        ] {
            assert_eq!(Presence::of(&state, now), presence, "{state:?}");
        }
    }
}
