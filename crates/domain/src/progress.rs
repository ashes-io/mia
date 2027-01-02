use crate::{ItemState, Mission, Workbench};

/// How many items of a mission are done, and how many somebody has begun with. What was canceled
/// counts for nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub begun: usize,
    pub all: usize,
}

impl Progress {
    /// How far `mission` is. A script that has called somebody counts its calls.
    pub fn of(mission: &Mission, workbench: &Workbench) -> Self {
        if let Some(workflow) = &mission.workflow
            && !workflow.calls.is_empty()
        {
            return Self {
                done: workflow.calls.iter().filter(|call| call.is_over()).count(),
                begun: workflow
                    .calls
                    .iter()
                    .filter(|call| !call.is_over() && call.member.is_some())
                    .count(),
                all: workflow.calls.len(),
            };
        }
        let parts = workbench.parts_of(mission.id).map(|item| item.state());
        let parts = parts.filter(|state| **state != ItemState::Canceled);
        let none = Self {
            done: 0,
            begun: 0,
            all: 0,
        };
        parts.fold(none, |sum, state| Self {
            done: sum.done + usize::from(*state == ItemState::Done),
            begun: sum.begun + usize::from(!matches!(state, ItemState::Done | ItemState::Planned)),
            all: sum.all + 1,
        })
    }
}
