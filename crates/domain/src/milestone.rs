//! The way of a mission whose goal is reached in milestones, one after the other.

use serde::{Deserialize, Serialize};

use crate::{Item, ItemId, ItemState, Mission, Stage, Workbench};

/// What an item stands for in the plan of its mission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    /// Something that one member does, in this milestone if the mission has any.
    Work { milestone: Option<ItemId> },
    /// Everything up to there, judged as a whole before the next one begins.
    Milestone,
    /// All of the mission.
    Goal,
}

impl Default for Scope {
    fn default() -> Self {
        Self::Work { milestone: None }
    }
}

/// What a mission is at now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Course<'a> {
    /// Whoever leads has to say which milestones there are, or what else there have to be because
    /// something was wrong with the whole.
    Plan,
    Milestone(&'a Item),
    /// Every milestone has passed, and all of it is held against the brief.
    Goal,
}

impl Workbench {
    /// The milestones of a mission in their order.
    pub fn milestones_of<'a>(&'a self, mission: &Mission) -> impl Iterator<Item = &'a Item> {
        let parts = self.parts_of(mission.id);
        parts.filter(|item| item.scope() == Some(Scope::Milestone))
    }

    /// Everything in a mission that can have to pass a gate, the goal itself among it.
    pub fn judged_in<'a>(&'a self, mission: &Mission) -> impl Iterator<Item = &'a Item> {
        let goal = self.item(mission.terms.goal);
        let goal = goal.filter(|goal| goal.scope() == Some(Scope::Goal));
        self.parts_of(mission.id).chain(goal)
    }

    /// `None` if the goal is not divided into milestones.
    pub fn course(&self, mission: &Mission) -> Option<Course<'_>> {
        let goal = self.item(mission.terms.goal)?.part.as_ref()?;
        if goal.mission != mission.id || goal.scope != Scope::Goal {
            return None;
        }
        let mut milestones = self.milestones_of(mission);
        if let Some(next) = milestones.find(|milestone| !milestone.is_closed()) {
            return Some(Course::Milestone(next));
        }
        Some(match goal.gate.stage() {
            Stage::Open | Stage::SentBack => Course::Plan,
            _ => Course::Goal,
        })
    }

    /// Whether anything of a mission has got through that can be held against its brief.
    pub fn has_passed_a_milestone(&self, mission: &Mission) -> bool {
        let mut milestones = self.milestones_of(mission);
        milestones.any(|milestone| *milestone.state() == ItemState::Done)
    }
}

impl Item {
    pub fn scope(&self) -> Option<Scope> {
        self.part.as_ref().map(|part| part.scope)
    }

    /// Whether it stands for all that is on the branch of a mission, and not for the work of one
    /// member.
    pub fn is_whole(&self) -> bool {
        matches!(self.scope(), Some(Scope::Milestone | Scope::Goal))
    }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use uuid::Uuid;

    use super::*;
    use crate::{
        CommitId, Duty, Fault, Formation, Gate, HandedIn, Judgement, MissionLimits, Part, Space,
        Terms, Worktree,
    };

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn item(n: u32, part: Part) -> Item {
        let owner = Space::without_project(id(1));
        let mut item = Item::new(id(n.into()), n, String::new(), String::new(), owner, NOW);
        item.part = Some(part);
        item
    }

    /// The mission 1 for the item 1, with these milestones.
    fn workbench(milestones: &[u32]) -> Workbench {
        let whole = |scope| {
            let duties = Formation::Teamwork.arrangement().goal_gate;
            Part::whole(id(1), scope, Vec::new(), Gate::new(duties.iter().cloned()))
        };
        let milestones = milestones.iter().map(|n| item(*n, whole(Scope::Milestone)));
        let goal = item(1, whole(Scope::Goal));
        let worktree = Worktree {
            repository: "/work/decoder/.git".into(),
            path: "/data/worktrees/decoder/faster-1".into(),
            folder: "/data/worktrees/decoder/faster-1".into(),
            branch: "mia/faster-1".into(),
            start: CommitId("0199abc".into()),
            target: Some("main".into()),
            left_out: 0,
        };
        let terms = Terms {
            goal: id(1),
            formation: Formation::Teamwork,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let space = Space::without_project(id(1));
        Workbench {
            items: [goal].into_iter().chain(milestones).collect(),
            missions: vec![Mission::new(id(1), space, id(10), terms, worktree, NOW)],
            ..Workbench::default()
        }
    }

    fn at(workbench: &Workbench) -> String {
        match workbench.course(&workbench.missions[0]) {
            None => "none".into(),
            Some(Course::Plan) => "plan".into(),
            Some(Course::Milestone(item)) => format!("#{}", item.number),
            Some(Course::Goal) => "goal".into(),
        }
    }

    fn goal(workbench: &mut Workbench) -> &mut Gate {
        &mut workbench.items[0].part.as_mut().unwrap().gate
    }

    #[test]
    fn milestones_come_one_after_the_other_and_then_the_goal() {
        let mut workbench = workbench(&[2, 3, 4]);
        assert_eq!(at(&workbench), "#2");
        workbench.items[1].finish(0, NOW).unwrap();
        assert_eq!(at(&workbench), "#3");
        workbench.items[2].cancel(0, NOW).unwrap();
        workbench.items[3].finish(0, NOW).unwrap();
        assert_eq!(at(&workbench), "plan", "nobody has handed in the whole yet");
        goal(&mut workbench).hand_in(id(1), String::new(), NOW);
        assert_eq!(at(&workbench), "goal");
    }

    #[test]
    fn what_is_wrong_with_the_whole_takes_another_milestone() {
        let mut workbench = workbench(&[2]);
        workbench.items[1].finish(0, NOW).unwrap();
        let gate = goal(&mut workbench);
        gate.hand_in(id(1), String::new(), NOW);
        gate.identify(HandedIn {
            commit: CommitId("a".into()),
            tree: "a".into(),
        });
        gate.ask(id(2), Duty::Audit).unwrap();
        let fault = Fault {
            text: "The table is missing.".into(),
            place: None,
        };
        let judgement = Judgement {
            checked: String::new(),
            faults: vec![fault],
            requirements: Vec::new(),
            at: NOW,
        };
        gate.judge(id(2), judgement).unwrap();
        assert_eq!(at(&workbench), "plan");

        let mut more = workbench.items[1].clone();
        (more.id, more.number) = (id(3), 3);
        more.reopen(NOW);
        workbench.items.push(more);
        assert_eq!(at(&workbench), "#3");
    }

    #[test]
    fn a_goal_that_is_not_judged_as_a_whole_has_no_milestones() {
        let mut workbench = workbench(&[]);
        assert_eq!(at(&workbench), "plan");
        assert!(!workbench.has_passed_a_milestone(&workbench.missions[0]));
        workbench.items[0].part = None;
        assert_eq!(at(&workbench), "none");
    }
}
