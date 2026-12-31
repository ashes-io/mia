use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Formation, Hurdle, MissionId, SessionId, Space, TeamId, Terms, Workbench};

/// A mission before it begins: it has no branch and no members, and waits for the user. It never
/// changes. If the bot thinks of something better, another one takes its place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    /// The mission that comes of it has the same.
    pub id: MissionId,
    pub space: Space,
    /// The conversation in which the bot has proposed it.
    pub session: SessionId,
    pub terms: Terms,
    /// What kept its mission from beginning when it was proposed.
    pub hurdle: Option<Hurdle>,
    pub since: Timestamp,
}

/// How the user wants something to be worked on. Without this the bot decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WishedMission {
    pub formation: Formation,
    /// `None` is the usual one of the bot.
    pub team: Option<TeamId>,
}

impl Workbench {
    pub fn proposal(&self, id: MissionId) -> Option<&Proposal> {
        self.proposals.iter().find(|proposal| proposal.id == id)
    }

    /// What only the user can mend before the mission of a proposal can begin, as far as mia knows.
    pub fn hurdle_of(&self, proposal: &Proposal) -> Option<Hurdle> {
        let project = proposal.space.project.and_then(|it| self.project(it));
        match project {
            Some(project) if !project.trusted => Some(Hurdle::NotTrusted),
            _ => (proposal.hurdle.clone()).filter(|it| *it != Hurdle::NotTrusted),
        }
    }

    /// The proposal that waits in `session`. There is never more than one per session.
    pub fn proposal_of_session(&self, session: SessionId) -> Option<&Proposal> {
        self.proposals
            .iter()
            .find(|proposal| proposal.session == session)
    }

    /// All proposals waiting in `space` across concurrent sessions.
    pub fn proposals_in(&self, space: Space) -> impl Iterator<Item = &Proposal> {
        self.proposals
            .iter()
            .filter(move |proposal| proposal.space == space)
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{Matter, MissionLimits, Need};

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    #[test]
    fn a_proposal_needs_the_user_in_the_conversation_where_it_was_made() {
        let terms = Terms {
            goal: id(1),
            formation: Formation::Swarm,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let proposal = Proposal {
            id: id(1),
            space: Space::without_project(id(1)),
            session: id(1),
            terms,
            hurdle: None,
            since: Timestamp::UNIX_EPOCH,
        };
        let workbench = Workbench {
            proposals: vec![proposal],
            ..Workbench::default()
        };
        let needs = workbench.overview(None, Timestamp::UNIX_EPOCH).needs_you;
        assert_eq!(needs, [Need::Proposal(&workbench.proposals[0])]);
        assert_eq!(needs[0].matter(), Matter::Session(id(1)));
        let of = |bot| {
            workbench
                .overview(Some(id(bot)), Timestamp::UNIX_EPOCH)
                .needs_you
                .len()
        };
        assert_eq!([of(1), of(2)], [1, 0]);
        assert_eq!(
            workbench.proposal_of_session(id(1)).map(|p| p.id),
            Some(id(1))
        );
        assert_eq!(workbench.proposal_of_session(id(2)), None);
        assert_eq!(
            workbench
                .proposals_in(Space::without_project(id(1)))
                .count(),
            1
        );
    }
}
