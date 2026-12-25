use serde::{Deserialize, Serialize};

use crate::{ChainId, InputId, MessageId, Outcome, Words};

/// What the user has said in a session and the agent has not begun with, in the order in which
/// it will get it: one prompt for each turn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Queue(Vec<Prompt>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    pub id: InputId,
    #[serde(flatten)]
    pub words: Words,
    pub state: PromptState,
    /// The chain into which the user has written it, if it was one.
    #[serde(default)]
    pub chain: Option<ChainId>,
    /// The post on the board of a mission as which the user has written it, if it was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<MessageId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PromptState {
    /// Goes to the agent as soon as that is free.
    Waiting,
    /// Kept back, because the turn before it failed or was stopped. It goes on after a turn that
    /// succeeds, or when the user says so.
    Held,
    /// Given to the agent, which has not begun with it yet.
    Sent,
    /// The program ended before the agent confirmed it. Only the user sends it again, because
    /// carrying out an instruction twice can do harm.
    Unconfirmed,
}

impl Queue {
    pub fn prompts(&self) -> &[Prompt] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn add(&mut self, id: InputId, words: Words, chain: Option<ChainId>) {
        self.0.push(Prompt {
            id,
            words,
            state: PromptState::Waiting,
            chain,
            post: None,
        });
    }

    /// What the user has said stands on a board, too.
    pub fn is_posted(&mut self, id: InputId, post: MessageId) {
        if let Some(prompt) = self.unsent(id) {
            prompt.post = Some(post);
        }
    }

    /// The prompt for the next turn. There is none while the agent has yet to begin with another.
    pub fn next(&self) -> Option<InputId> {
        let mut prompts = self.0.iter();
        let waiting = prompts.find(|prompt| prompt.state == PromptState::Waiting)?;
        (!self.is_sent_something()).then_some(waiting.id)
    }

    /// The prompt is about to be given to the agent.
    pub fn send(&mut self, id: InputId) -> Option<Prompt> {
        let prompt = self.unsent(id)?;
        prompt.state = PromptState::Sent;
        Some(prompt.clone())
    }

    /// The agent has begun with the prompt, which leaves the queue.
    pub fn take(&mut self, id: InputId) -> Option<Prompt> {
        let sent = |prompt: &Prompt| prompt.id == id && prompt.state == PromptState::Sent;
        let place = self.0.iter().position(sent)?;
        Some(self.0.remove(place))
    }

    /// Lets the prompt go before all others. False if there is none that could.
    pub fn put_first(&mut self, id: InputId) -> bool {
        let Some(place) = self.0.iter().position(|prompt| prompt.id == id) else {
            return false;
        };
        if self.0[place].state == PromptState::Sent {
            return false;
        }
        self.0[place].state = PromptState::Waiting;
        self.0[..=place].rotate_right(1);
        true
    }

    /// The user takes the prompt back. False if there is none that has not been sent.
    pub fn remove(&mut self, id: InputId) -> bool {
        let found = self.unsent(id).is_some();
        if found {
            self.0.retain(|prompt| prompt.id != id);
        }
        found
    }

    pub fn turn_ended(&mut self, outcome: &Outcome) {
        for Prompt { state, .. } in &mut self.0 {
            *state = match (outcome, *state) {
                (Outcome::Completed, PromptState::Held) => PromptState::Waiting,
                (Outcome::Failed { .. }, PromptState::Waiting)
                // An agent that is interrupted drops what it had not begun with.
                | (Outcome::Interrupted, PromptState::Waiting | PromptState::Sent) => {
                    PromptState::Held
                }
                (_, state) => state,
            };
        }
    }

    /// The agent's program is gone, and nobody knows what it has done with what it was sent.
    pub fn program_ended(&mut self) {
        for Prompt { state, .. } in &mut self.0 {
            *state = match *state {
                PromptState::Sent => PromptState::Unconfirmed,
                PromptState::Waiting => PromptState::Held,
                state => state,
            };
        }
    }

    /// Whether the agent has yet to begin with something.
    pub fn is_sent_something(&self) -> bool {
        self.0
            .iter()
            .any(|prompt| prompt.state == PromptState::Sent)
    }

    fn unsent(&mut self, id: InputId) -> Option<&mut Prompt> {
        self.0
            .iter_mut()
            .find(|prompt| prompt.id == id && prompt.state != PromptState::Sent)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::{PromptState::*, *};

    fn id(n: u128) -> InputId {
        Uuid::from_u128(n).into()
    }

    /// Prompts 1, 2 and so on in these states.
    fn queue(states: &[PromptState]) -> Queue {
        let prompts = (1..).zip(states).map(|(n, &state)| Prompt {
            id: id(n),
            words: n.to_string().into(),
            state,
            chain: None,
            post: None,
        });
        Queue(prompts.collect())
    }

    fn states(queue: &Queue) -> Vec<PromptState> {
        queue.prompts().iter().map(|prompt| prompt.state).collect()
    }

    #[test]
    fn a_prompt_that_was_kept_without_pictures_can_still_be_read() {
        let kept = json!([{"id": id(1), "text": "Test it", "state": "Waiting", "chain": null}]);
        let read: Queue = serde_json::from_value(kept.clone()).unwrap();
        assert_eq!(read.prompts()[0].words, "Test it".into());
        assert_eq!(serde_json::to_value(&read).unwrap(), kept);
    }

    #[test]
    fn prompts_go_one_at_a_time_in_the_order_they_were_said() {
        let mut queue = Queue::default();
        queue.add(id(1), "Test it".into(), None);
        queue.add(id(2), "Commit it".into(), None);
        assert_eq!(queue.next(), Some(id(1)));

        assert_eq!(queue.send(id(1)).unwrap().words, "Test it".into());
        assert_eq!(queue.next(), None);
        assert_eq!(queue.take(id(1)).unwrap().words.text, "Test it");
        assert_eq!(queue.next(), Some(id(2)));
    }

    #[test]
    fn a_turn_that_fails_or_is_stopped_holds_the_queue_until_one_succeeds() {
        let failed = Outcome::Failed {
            reason: "500".into(),
            retry_at: None,
        };
        for outcome in [failed, Outcome::Interrupted] {
            let mut queue = queue(&[Waiting, Waiting]);
            queue.turn_ended(&outcome);
            assert_eq!(states(&queue), [Held, Held]);
            assert_eq!(queue.next(), None);

            queue.add(id(3), "Try again".into(), None);
            assert_eq!(queue.next(), Some(id(3)));
            queue.send(id(3));
            queue.take(id(3));
            queue.turn_ended(&Outcome::Completed);
            assert_eq!(queue.next(), Some(id(1)));
        }
    }

    #[test]
    fn what_an_interrupted_agent_had_not_begun_with_is_held() {
        let mut queue = queue(&[Sent, Waiting]);
        queue.turn_ended(&Outcome::Interrupted);
        assert_eq!(states(&queue), [Held, Held]);
    }

    #[test]
    fn what_was_sent_while_the_agent_worked_still_comes_after_that_turn() {
        for outcome in [
            Outcome::Completed,
            Outcome::Failed {
                reason: "500".into(),
                retry_at: None,
            },
        ] {
            let mut queue = queue(&[Sent]);
            queue.turn_ended(&outcome);
            assert_eq!(states(&queue), [Sent]);
        }
    }

    #[test]
    fn a_program_that_ends_leaves_unconfirmed_what_it_was_sent() {
        let mut queue = queue(&[Sent, Waiting, Held, Unconfirmed]);
        queue.program_ended();
        assert_eq!(states(&queue), [Unconfirmed, Held, Held, Unconfirmed]);
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn the_user_can_have_any_prompt_go_next_unless_it_is_sent() {
        let mut queue = queue(&[Unconfirmed, Held, Waiting, Sent]);
        for n in [1, 2, 3] {
            assert!(queue.put_first(id(n)));
        }
        assert!(!queue.put_first(id(4)));
        assert!(!queue.put_first(id(5)));
        assert_eq!(states(&queue), [Waiting, Waiting, Waiting, Sent]);
        assert_eq!(queue.prompts()[0].id, id(3));
    }

    #[test]
    fn a_prompt_can_be_taken_back_until_it_is_sent() {
        let mut queue = queue(&[Waiting, Held, Unconfirmed, Sent]);
        for n in [1, 2, 3] {
            assert!(queue.remove(id(n)));
        }
        assert!(!queue.remove(id(4)));
        assert_eq!(states(&queue), [Sent]);
    }

    #[test]
    fn what_was_never_sent_is_not_taken() {
        let mut queue = queue(&[Waiting]);
        assert_eq!(queue.take(id(1)), None);
        assert_eq!(queue.take(id(7)), None);
        assert_eq!(states(&queue), [Waiting]);
    }
}
