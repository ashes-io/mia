use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{ItemId, Part, SessionId, Space, Workbench};

/// A piece of work that is tracked until it is done or canceled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// The short number the user sees, as in `#12`.
    pub number: u32,
    pub title: String,
    /// What has to be true for the item to be done.
    pub done_means: String,
    pub owner: Space,
    /// The originating bot session for this item, when scoped to one line of work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    state: ItemState,
    #[serde(default)]
    since: Timestamp,
    #[serde(default)]
    past: Vec<Past>,
    /// The session whose agent asked the user last, and hears the answer.
    #[serde(default)]
    pub asker: Option<SessionId>,
    /// What it is in the plan of a mission, if it belongs to one.
    #[serde(default)]
    pub part: Option<Part>,
}

/// A state that an item was in before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Past {
    pub state: ItemState,
    pub since: Timestamp,
    /// What the user has decided, if that is how it ended.
    pub answer: Option<String>,
}

/// Something that the user has decided about an item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decided<'a> {
    pub item: &'a Item,
    pub decision: &'a Decision,
    pub answer: &'a str,
    pub at: Timestamp,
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
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub question: String,
    /// Suggested answers. The user may always write their own.
    pub answers: Vec<Answer>,
    /// More than one answer may be picked.
    #[serde(default)]
    pub several: bool,
    /// The worker whose changes it is about. What the user does with them answers it.
    #[serde(default)]
    pub changes_of: Option<SessionId>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub text: String,
    /// What picking it would mean.
    #[serde(default)]
    pub detail: Option<String>,
    pub recommended: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ItemError {
    #[error("the item is already closed")]
    Closed,
    #[error("the item has {0} running worker(s)")]
    WorkersRunning(usize),
    #[error("the item is not waiting for a decision")]
    NothingToDecide,
}

impl Item {
    pub fn new(
        id: ItemId,
        number: u32,
        title: String,
        done_means: String,
        owner: Space,
        now: Timestamp,
    ) -> Self {
        Self {
            id,
            number,
            title,
            done_means,
            owner,
            session: None,
            state: ItemState::Planned,
            since: now,
            past: Vec::new(),
            asker: None,
            part: None,
        }
    }

    pub fn state(&self) -> &ItemState {
        &self.state
    }

    /// When the item came into its state.
    pub fn since(&self) -> Timestamp {
        self.since
    }

    /// The states it was in before, the first one first.
    pub fn past(&self) -> &[Past] {
        &self.past
    }

    /// What the user has decided about it, the first decision first.
    pub fn decided(&self) -> impl Iterator<Item = Decided<'_>> {
        // A state ends when the next one begins.
        let next = self.past.iter().skip(1).map(|past| past.since);
        let ends = next.chain([self.since]);
        (self.past.iter().zip(ends)).filter_map(|(past, at)| match (&past.state, &past.answer) {
            (ItemState::NeedsYou(decision), Some(answer)) => Some(Decided {
                item: self,
                decision,
                answer,
                at,
            }),
            _ => None,
        })
    }

    pub fn is_closed(&self) -> bool {
        matches!(self.state, ItemState::Done | ItemState::Canceled)
    }

    /// Work goes on, or begins.
    pub fn proceed(&mut self, now: Timestamp) -> Result<(), ItemError> {
        self.change(ItemState::InProgress, now)
    }

    pub fn wait(&mut self, on: String, now: Timestamp) -> Result<(), ItemError> {
        self.change(ItemState::Waiting { on }, now)
    }

    pub fn ask(&mut self, decision: Decision, now: Timestamp) -> Result<(), ItemError> {
        self.change(ItemState::NeedsYou(decision), now)
    }

    /// The user has decided. Returns the question that was open.
    pub fn decide(&mut self, answer: &str, now: Timestamp) -> Result<Decision, ItemError> {
        let ItemState::NeedsYou(decision) = &self.state else {
            return Err(ItemError::NothingToDecide);
        };
        let decision = decision.clone();
        self.enter(ItemState::InProgress, Some(answer.into()), now);
        Ok(decision)
    }

    pub fn finish(&mut self, running_workers: usize, now: Timestamp) -> Result<(), ItemError> {
        self.close(ItemState::Done, running_workers, now)
    }

    pub fn cancel(&mut self, running_workers: usize, now: Timestamp) -> Result<(), ItemError> {
        self.close(ItemState::Canceled, running_workers, now)
    }

    /// Takes a closed item up again.
    pub fn reopen(&mut self, now: Timestamp) {
        if self.is_closed() {
            self.enter(ItemState::InProgress, None, now);
        }
    }

    pub fn hand_to(&mut self, owner: Space) -> Result<(), ItemError> {
        self.require_open()?;
        self.owner = owner;
        self.session = None;
        Ok(())
    }

    fn close(
        &mut self,
        state: ItemState,
        running_workers: usize,
        now: Timestamp,
    ) -> Result<(), ItemError> {
        self.require_open()?;
        if running_workers > 0 {
            return Err(ItemError::WorkersRunning(running_workers));
        }
        self.change(state, now)
    }

    fn change(&mut self, state: ItemState, now: Timestamp) -> Result<(), ItemError> {
        self.require_open()?;
        // Saying again that work goes on does not start the clock anew.
        if self.state != state {
            self.enter(state, None, now);
        }
        Ok(())
    }

    fn enter(&mut self, state: ItemState, answer: Option<String>, now: Timestamp) {
        self.past.push(Past {
            state: std::mem::replace(&mut self.state, state),
            since: std::mem::replace(&mut self.since, now),
            answer,
        });
    }

    fn require_open(&self) -> Result<(), ItemError> {
        if self.is_closed() {
            Err(ItemError::Closed)
        } else {
            Ok(())
        }
    }
}

impl Workbench {
    /// Whether `item` belongs to the line of work of `session`.
    pub fn item_belongs_to_session(&self, item: &Item, session: SessionId) -> bool {
        if let Some(part) = &item.part
            && let Some(mission) = self.mission(part.mission)
        {
            return self
                .mission_owner_session(mission)
                .is_some_and(|owner| owner.id == session)
                || mission.member(session).is_some();
        }
        if let Some(mission) = self
            .missions
            .iter()
            .find(|mission| mission.terms.goal == item.id)
        {
            return self
                .mission_owner_session(mission)
                .is_some_and(|owner| owner.id == session)
                || mission.member(session).is_some();
        }
        match item.session {
            Some(owner) => owner == session,
            None => self.home(item.owner).is_some_and(|home| home.id == session),
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    fn bot(n: u128) -> Space {
        Space::without_project(Uuid::from_u128(n).into())
    }

    fn item() -> Item {
        Item::new(
            Uuid::from_u128(1).into(),
            12,
            "Fix the decoder".into(),
            "tests pass".into(),
            bot(1),
            at(0),
        )
    }

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(60 * minute).unwrap()
    }

    fn decision() -> Decision {
        Decision {
            question: "Merge now?".into(),
            answers: vec![
                Answer {
                    text: "Merge".into(),
                    recommended: true,
                    ..Answer::default()
                },
                Answer {
                    text: "Wait".into(),
                    ..Answer::default()
                },
            ],
            several: false,
            changes_of: None,
        }
    }

    #[test]
    fn a_new_item_is_planned() {
        assert_eq!(item().state(), &ItemState::Planned);
    }

    #[test]
    fn what_the_user_decided_is_remembered_with_when() {
        let mut item = item();
        item.ask(decision(), at(1)).unwrap();
        // A question that the bot takes back is none that was decided.
        item.proceed(at(2)).unwrap();
        item.ask(decision(), at(3)).unwrap();
        item.decide("Wait", at(5)).unwrap();
        item.ask(decision(), at(6)).unwrap();
        item.decide("Merge", at(7)).unwrap();
        item.finish(0, at(9)).unwrap();
        let decided: Vec<_> = item.decided().map(|it| (it.answer, it.at)).collect();
        assert_eq!(decided, [("Wait", at(5)), ("Merge", at(7))]);
        assert_eq!(item.decided().next().unwrap().decision, &decision());
    }

    #[test]
    fn a_decision_returns_the_item_to_work_with_the_question_that_was_open() {
        let mut item = item();
        item.ask(decision(), at(1)).unwrap();
        assert_eq!(item.state(), &ItemState::NeedsYou(decision()));

        assert_eq!(item.decide("Merge", at(1)), Ok(decision()));
        assert_eq!(item.state(), &ItemState::InProgress);
        let again = item.decide("Merge", at(1));
        assert_eq!(again, Err(ItemError::NothingToDecide));
    }

    #[test]
    fn an_open_item_moves_freely_between_working_waiting_and_asking() {
        let mut item = item();
        item.proceed(at(1)).unwrap();
        item.wait("CI".into(), at(1)).unwrap();
        assert_eq!(item.state(), &ItemState::Waiting { on: "CI".into() });
        item.ask(decision(), at(1)).unwrap();
        item.proceed(at(1)).unwrap();
        assert_eq!(item.state(), &ItemState::InProgress);
    }

    #[test]
    fn an_item_remembers_what_has_happened_to_it() {
        let mut item = item();
        item.ask(decision(), at(1)).unwrap();
        item.decide("Merge", at(2)).unwrap();
        item.finish(0, at(3)).unwrap();
        item.reopen(at(4));
        let past = |state, minute, answer: Option<&str>| Past {
            state,
            since: at(minute),
            answer: answer.map(str::to_owned),
        };
        let expected = [
            past(ItemState::Planned, 0, None),
            past(ItemState::NeedsYou(decision()), 1, Some("Merge")),
            past(ItemState::InProgress, 2, None),
            past(ItemState::Done, 3, None),
        ];
        assert_eq!(item.past(), expected);
    }

    #[test]
    fn an_item_knows_since_when_it_is_in_its_state() {
        let mut item = item();
        assert_eq!(item.since(), at(0));
        item.proceed(at(1)).unwrap();
        item.proceed(at(2)).unwrap();
        assert_eq!(item.since(), at(1));
        item.ask(decision(), at(3)).unwrap();
        assert_eq!(item.since(), at(3));
        item.decide("Merge", at(4)).unwrap();
        assert_eq!(item.since(), at(4));
        item.finish(0, at(5)).unwrap();
        assert_eq!(item.since(), at(5));
        item.reopen(at(6));
        assert_eq!(item.since(), at(6));
    }

    #[test]
    fn an_item_with_running_workers_cannot_be_closed() {
        let mut item = item();
        assert_eq!(item.finish(2, at(1)), Err(ItemError::WorkersRunning(2)));
        assert_eq!(item.cancel(1, at(1)), Err(ItemError::WorkersRunning(1)));
        assert!(!item.is_closed());

        item.finish(0, at(1)).unwrap();
        assert_eq!(item.state(), &ItemState::Done);
    }

    #[test]
    fn a_closed_item_changes_only_by_being_reopened() {
        for close in [Item::finish, Item::cancel] {
            let mut item = item();
            close(&mut item, 0, at(1)).unwrap();
            assert!(item.is_closed());
            assert_eq!(item.proceed(at(1)), Err(ItemError::Closed));
            assert_eq!(item.wait("CI".into(), at(1)), Err(ItemError::Closed));
            assert_eq!(item.ask(decision(), at(1)), Err(ItemError::Closed));
            assert_eq!(item.finish(0, at(1)), Err(ItemError::Closed));
            assert_eq!(item.cancel(0, at(1)), Err(ItemError::Closed));
            assert_eq!(item.hand_to(bot(2)), Err(ItemError::Closed));

            item.reopen(at(1));
            assert_eq!(item.state(), &ItemState::InProgress);
        }
    }

    #[test]
    fn a_handoff_changes_the_owner_clears_session_and_keeps_state() {
        let mut item = item();
        item.session = Some(Uuid::from_u128(55).into());
        item.ask(decision(), at(1)).unwrap();
        item.hand_to(bot(2)).unwrap();
        assert_eq!(item.owner, bot(2));
        assert_eq!(item.session, None);
        assert_eq!(item.state(), &ItemState::NeedsYou(decision()));
    }
}
