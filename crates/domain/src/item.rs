use serde::{Deserialize, Serialize};

use crate::{BotId, ItemId};

/// A piece of work that is tracked until it is done or canceled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// The short number the user sees, as in `#12`.
    pub number: u32,
    pub title: String,
    /// What has to be true for the item to be done.
    pub done_means: String,
    pub owner: BotId,
    state: ItemState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ItemState {
    Planned,
    InProgress,
    /// Depends on something outside mia, and so interrupts nobody.
    Waiting {
        on: String,
    },
    NeedsYou(Decision),
    Done,
    Canceled,
}

/// Something only the user can decide.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub question: String,
    /// Suggested answers. The user may always write their own.
    pub answers: Vec<Answer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub text: String,
    pub recommended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ItemError {
    #[error("the item is already closed")]
    Closed,
    #[error("the item has {0} running worker(s)")]
    WorkersRunning(usize),
    #[error("the item is not waiting for a decision")]
    NothingToDecide,
}

impl Item {
    pub fn new(id: ItemId, number: u32, title: String, done_means: String, owner: BotId) -> Self {
        Self {
            id,
            number,
            title,
            done_means,
            owner,
            state: ItemState::Planned,
        }
    }

    pub fn state(&self) -> &ItemState {
        &self.state
    }

    pub fn is_closed(&self) -> bool {
        matches!(self.state, ItemState::Done | ItemState::Canceled)
    }

    /// Work goes on, or begins.
    pub fn proceed(&mut self) -> Result<(), ItemError> {
        self.change(ItemState::InProgress)
    }

    pub fn wait(&mut self, on: String) -> Result<(), ItemError> {
        self.change(ItemState::Waiting { on })
    }

    pub fn ask(&mut self, decision: Decision) -> Result<(), ItemError> {
        self.change(ItemState::NeedsYou(decision))
    }

    /// The user has decided. Returns the question that was open.
    pub fn decide(&mut self) -> Result<Decision, ItemError> {
        match std::mem::replace(&mut self.state, ItemState::InProgress) {
            ItemState::NeedsYou(decision) => Ok(decision),
            other => {
                self.state = other;
                Err(ItemError::NothingToDecide)
            }
        }
    }

    pub fn finish(&mut self, running_workers: usize) -> Result<(), ItemError> {
        self.close(ItemState::Done, running_workers)
    }

    pub fn cancel(&mut self, running_workers: usize) -> Result<(), ItemError> {
        self.close(ItemState::Canceled, running_workers)
    }

    /// Takes a closed item up again.
    pub fn reopen(&mut self) {
        if self.is_closed() {
            self.state = ItemState::InProgress;
        }
    }

    pub fn hand_to(&mut self, owner: BotId) -> Result<(), ItemError> {
        self.require_open()?;
        self.owner = owner;
        Ok(())
    }

    fn close(&mut self, state: ItemState, running_workers: usize) -> Result<(), ItemError> {
        self.require_open()?;
        if running_workers > 0 {
            return Err(ItemError::WorkersRunning(running_workers));
        }
        self.change(state)
    }

    fn change(&mut self, state: ItemState) -> Result<(), ItemError> {
        self.require_open()?;
        self.state = state;
        Ok(())
    }

    fn require_open(&self) -> Result<(), ItemError> {
        if self.is_closed() {
            Err(ItemError::Closed)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn bot(n: u128) -> BotId {
        Uuid::from_u128(n).into()
    }

    fn item() -> Item {
        Item::new(
            Uuid::from_u128(1).into(),
            12,
            "Fix the decoder".into(),
            "tests pass".into(),
            bot(1),
        )
    }

    fn decision() -> Decision {
        Decision {
            question: "Merge now?".into(),
            answers: vec![
                Answer {
                    text: "Merge".into(),
                    recommended: true,
                },
                Answer {
                    text: "Wait".into(),
                    recommended: false,
                },
            ],
        }
    }

    #[test]
    fn a_new_item_is_planned() {
        assert_eq!(item().state(), &ItemState::Planned);
    }

    #[test]
    fn a_decision_returns_the_item_to_work_with_the_question_that_was_open() {
        let mut item = item();
        item.ask(decision()).unwrap();
        assert_eq!(item.state(), &ItemState::NeedsYou(decision()));

        assert_eq!(item.decide(), Ok(decision()));
        assert_eq!(item.state(), &ItemState::InProgress);
        assert_eq!(item.decide(), Err(ItemError::NothingToDecide));
    }

    #[test]
    fn an_open_item_moves_freely_between_working_waiting_and_asking() {
        let mut item = item();
        item.proceed().unwrap();
        item.wait("CI".into()).unwrap();
        assert_eq!(item.state(), &ItemState::Waiting { on: "CI".into() });
        item.ask(decision()).unwrap();
        item.proceed().unwrap();
        assert_eq!(item.state(), &ItemState::InProgress);
    }

    #[test]
    fn an_item_with_running_workers_cannot_be_closed() {
        let mut item = item();
        assert_eq!(item.finish(2), Err(ItemError::WorkersRunning(2)));
        assert_eq!(item.cancel(1), Err(ItemError::WorkersRunning(1)));
        assert!(!item.is_closed());

        item.finish(0).unwrap();
        assert_eq!(item.state(), &ItemState::Done);
    }

    #[test]
    fn a_closed_item_changes_only_by_being_reopened() {
        for close in [Item::finish, Item::cancel] {
            let mut item = item();
            close(&mut item, 0).unwrap();
            assert!(item.is_closed());
            assert_eq!(item.proceed(), Err(ItemError::Closed));
            assert_eq!(item.wait("CI".into()), Err(ItemError::Closed));
            assert_eq!(item.ask(decision()), Err(ItemError::Closed));
            assert_eq!(item.finish(0), Err(ItemError::Closed));
            assert_eq!(item.cancel(0), Err(ItemError::Closed));
            assert_eq!(item.hand_to(bot(2)), Err(ItemError::Closed));

            item.reopen();
            assert_eq!(item.state(), &ItemState::InProgress);
        }
    }

    #[test]
    fn a_handoff_changes_the_owner_and_nothing_else() {
        let mut item = item();
        item.ask(decision()).unwrap();
        item.hand_to(bot(2)).unwrap();
        assert_eq!(item.owner, bot(2));
        assert_eq!(item.state(), &ItemState::NeedsYou(decision()));
    }
}
