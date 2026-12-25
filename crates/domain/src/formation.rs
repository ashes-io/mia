use serde::{Deserialize, Serialize};

use crate::Duty;

/// How a mission is arranged. What that means is all in its [`Arrangement`], so nothing else in mia
/// asks which formation a mission has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Formation {
    Orchestrator,
    Swarm,
    Teamwork,
    Workflow,
}

/// The rules of a formation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrangement {
    pub lead: Leads,
    pub talks_with: TalksWith,
    /// What the user has to agree to before anything begins.
    pub needs_approval: Option<NeedsApproval>,
    /// The duties that have to pass every item before it is joined. If there are none, whoever
    /// leads says whether the work is good.
    pub gate: &'static [Duty],
    /// The duties that have to pass everything there is at the end of each milestone. If there are
    /// none, the goal is not divided into milestones.
    pub milestone_gate: &'static [Duty],
    /// The duties that hold everything against the brief before the goal counts as reached.
    pub goal_gate: &'static [Duty],
    /// The items that one judge has to do with at the same time. For more there is another judge.
    pub items_per_judge: usize,
}

impl Arrangement {
    /// Every duty that this formation asks for at any gate, each once.
    pub fn judges(&self) -> Vec<Duty> {
        let mut duties = Vec::new();
        for duty in [self.gate, self.milestone_gate, self.goal_gate]
            .into_iter()
            .flatten()
        {
            if !duties.contains(duty) {
                duties.push(duty.clone());
            }
        }
        duties
    }
}

/// Who divides the goal and hands out the parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leads {
    /// The one that the user talks to.
    Bot,
    /// A member with that duty. The bot stays with the user.
    Member,
    Script,
}

/// Who may write to whom in a mission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TalksWith {
    /// Each member and whoever leads write to each other.
    Lead,
    /// Everybody writes to everybody.
    Everybody,
    /// Results go to the script, and nothing else is said.
    Nobody,
}

/// What a mission begins with once the user has agreed to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeedsApproval {
    /// What is to be reached, and how one can tell.
    Brief,
    Script,
}

impl Formation {
    pub const ALL: [Self; 4] = [
        Self::Orchestrator,
        Self::Swarm,
        Self::Teamwork,
        Self::Workflow,
    ];

    /// How agents and the user call it to each other.
    pub fn name(self) -> &'static str {
        match self {
            Self::Orchestrator => "orchestrator",
            Self::Swarm => "swarm",
            Self::Teamwork => "teamwork",
            Self::Workflow => "workflow",
        }
    }

    pub fn arrangement(self) -> Arrangement {
        match self {
            Self::Orchestrator => Arrangement {
                lead: Leads::Bot,
                talks_with: TalksWith::Lead,
                needs_approval: None,
                gate: &[],
                milestone_gate: &[],
                goal_gate: &[],
                items_per_judge: 3,
            },
            Self::Swarm => Arrangement {
                lead: Leads::Bot,
                talks_with: TalksWith::Everybody,
                needs_approval: None,
                gate: &[Duty::Review],
                milestone_gate: &[],
                goal_gate: &[],
                items_per_judge: 4,
            },
            Self::Teamwork => Arrangement {
                lead: Leads::Member,
                talks_with: TalksWith::Lead,
                needs_approval: Some(NeedsApproval::Brief),
                gate: &[Duty::Review],
                milestone_gate: &[Duty::Review, Duty::Challenge, Duty::Audit],
                goal_gate: &[Duty::Audit],
                items_per_judge: 2,
            },
            Self::Workflow => Arrangement {
                lead: Leads::Script,
                talks_with: TalksWith::Nobody,
                needs_approval: Some(NeedsApproval::Script),
                gate: &[],
                milestone_gate: &[],
                goal_gate: &[],
                items_per_judge: 1,
            },
        }
    }
}
