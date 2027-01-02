use serde::{Deserialize, Serialize};

use crate::{MissionId, NeedsApproval, Proposal, ProposalCommand, Terms, Workbench};

/// A mission as the user wants to begin it. As long as they have not, nobody else knows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wanted {
    pub title: String,
    pub done_means: String,
    pub terms: Terms,
}

impl Wanted {
    /// What a bot has proposed, as long as the user has changed nothing.
    pub fn as_proposed(proposal: &Proposal, workbench: &Workbench) -> Self {
        let goal = workbench.item(proposal.terms.goal);
        let (title, done_means) = goal
            .map(|goal| (goal.title.clone(), goal.done_means.clone()))
            .unwrap_or_default();
        Self {
            title,
            done_means,
            terms: proposal.terms.clone(),
        }
    }

    /// What was written for another formation is left out.
    pub fn begin(mut self, proposal: MissionId) -> ProposalCommand {
        let needed = self.terms.formation.arrangement().needs_approval;
        let terms = &mut self.terms;
        terms
            .brief
            .take_if(|_| needed != Some(NeedsApproval::Brief));
        (terms.script).take_if(|_| needed != Some(NeedsApproval::Script));
        ProposalCommand::Begin {
            proposal,
            title: self.title,
            done_means: self.done_means,
            terms: Box::new(self.terms),
        }
    }
}
