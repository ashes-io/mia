use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{ChainId, Message, Party};

/// Keeps bots from talking forever and from doing too much at once. Every value can be changed by
/// the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub text_bytes: usize,
    pub hops: u32,
    /// Messages from one sender to one receiver within `pair_window`.
    pub per_pair: usize,
    pub pair_window: SignedDuration,
    /// The same text to the same receiver is refused for this long.
    pub repeat_window: SignedDuration,
    /// Agent turns in one chain without a word from the user.
    pub turns: u32,
    /// Sessions that work at the same time. Nothing that begins by itself goes beyond this, but
    /// an agent that the user speaks to always answers.
    pub sessions: usize,
    /// Runs that an automation begins within a day unless the user has set the times. Anyone can
    /// comment on a public repository, and each run costs.
    pub runs_a_day: u32,
}

impl Limits {
    /// The part of the settings that holds them.
    pub const NAME: &str = "limits";
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            text_bytes: 8 * 1024,
            hops: 24,
            per_pair: 12,
            pair_window: SignedDuration::from_mins(5),
            repeat_window: SignedDuration::from_secs(30),
            turns: 50,
            sessions: 4,
            runs_a_day: 50,
        }
    }
}

/// A limit whose reaching pauses the chain until the user speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Limit {
    Hops,
    Pair,
    Turns,
}

/// What happens to a message that was accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    Deliver,
    /// Stored, but nothing in the chain moves until the user speaks.
    Paused(Limit),
}

/// Why a message was not accepted at all. The sender is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("the text is longer than {0} bytes")]
    TooLong(usize),
    #[error("this sender may not send this kind of message to this receiver")]
    NotAllowed,
    #[error("the same text was sent to this receiver a moment ago")]
    Repeated,
}

/// What the work in a session follows from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    pub chain: ChainId,
    /// The hop of the messages that the session sends now.
    pub hop: u32,
}

/// Counts what has happened since the user last spoke.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chain {
    pub id: ChainId,
    turns: u32,
    /// The hop from which the limit is counted.
    first_hop: u32,
    last_hop: u32,
    recent: Vec<Sent>,
    paused: Option<Limit>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Sent {
    from: Party,
    to: Party,
    text: String,
    at: Timestamp,
}

impl Chain {
    pub fn new(id: ChainId) -> Self {
        Self {
            id,
            turns: 0,
            first_hop: 0,
            last_hop: 0,
            recent: Vec::new(),
            paused: None,
        }
    }

    pub fn paused(&self) -> Option<Limit> {
        self.paused
    }

    /// Takes a new message into account.
    pub fn admit(&mut self, message: &Message, limits: &Limits) -> Result<Admission, Refusal> {
        if message.text.len() > limits.text_bytes {
            return Err(Refusal::TooLong(limits.text_bytes));
        }
        if !message.kind.is_allowed(message.from, message.to) {
            return Err(Refusal::NotAllowed);
        }
        let now = message.sent_at;
        let age = |sent: &Sent| now.duration_since(sent.at);
        let is_repeated = |sent: &Sent| {
            (sent.from, sent.to) == (message.from, message.to) && sent.text == message.text
        };
        let mut recent = self.recent.iter();
        if recent.any(|sent| is_repeated(sent) && age(sent) < limits.repeat_window) {
            return Err(Refusal::Repeated);
        }

        let remembered = limits.pair_window.max(limits.repeat_window);
        self.recent.retain(|sent| age(sent) < remembered);
        let sent_to_receiver = self
            .recent
            .iter()
            .filter(|sent| (sent.from, sent.to) == (message.from, message.to))
            .filter(|sent| age(sent) < limits.pair_window)
            .count();
        self.recent.push(Sent {
            from: message.from,
            to: message.to,
            text: message.text.clone(),
            at: now,
        });
        self.last_hop = self.last_hop.max(message.hop);

        if message.hop.saturating_sub(self.first_hop) > limits.hops {
            self.paused.get_or_insert(Limit::Hops);
        } else if sent_to_receiver >= limits.per_pair {
            self.paused.get_or_insert(Limit::Pair);
        }
        Ok(self.paused.map_or(Admission::Deliver, Admission::Paused))
    }

    /// An agent is about to start a turn in this chain. `false` means it must not.
    pub fn begin_turn(&mut self, limits: &Limits) -> bool {
        if self.turns >= limits.turns {
            self.paused.get_or_insert(Limit::Turns);
        }
        if self.paused.is_some() {
            return false;
        }
        self.turns += 1;
        true
    }

    /// Any word from the user lets the chain go on with fresh counts.
    pub fn user_spoke(&mut self) {
        *self = Self {
            first_hop: self.last_hop,
            last_hop: self.last_hop,
            ..Self::new(self.id)
        };
    }
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan as _;
    use uuid::Uuid;

    use super::*;
    use crate::{Delivery, Kind, MessageId};

    fn chain() -> Chain {
        Chain::new(Uuid::from_u128(1).into())
    }

    fn bot(n: u128) -> Party {
        Party::Bot(Uuid::from_u128(n).into())
    }

    /// A question from bot 1 to bot 2, `second` seconds after the start.
    fn question(second: i64, hop: u32, text: &str) -> Message {
        Message {
            id: MessageId(second as u64),
            chain: Uuid::from_u128(1).into(),
            hop,
            from: bot(1),
            to: bot(2),
            kind: Kind::Question,
            text: text.into(),
            item: None,
            sent_at: Timestamp::UNIX_EPOCH + second.seconds(),
            delivery: Delivery::Waiting,
        }
    }

    #[test]
    fn the_defaults_are_the_documented_ones() {
        let limits = Limits::default();
        assert_eq!((limits.hops, limits.per_pair, limits.turns), (24, 12, 50));
        assert_eq!(limits.sessions, 4);
        assert_eq!(limits.pair_window, SignedDuration::from_secs(300));
        assert_eq!(limits.repeat_window, SignedDuration::from_secs(30));
        assert_eq!(limits.text_bytes, 8192);
    }

    #[test]
    fn two_bots_that_answer_each_other_forever_are_paused_at_the_hop_limit() {
        let (mut chain, limits) = (chain(), Limits::default());
        let paused_at = (1..100).find(|&hop| {
            // One message a minute stays below the rate limit.
            let mut message = question(hop * 60, hop as u32, &format!("ping {hop}"));
            if hop % 2 == 0 {
                (message.from, message.to) = (message.to, message.from);
            }
            chain.admit(&message, &limits) == Ok(Admission::Paused(Limit::Hops))
        });
        assert_eq!(paused_at, Some(25));
        assert_eq!(chain.paused(), Some(Limit::Hops));
    }

    #[test]
    fn a_burst_to_one_receiver_pauses_the_chain_but_a_steady_flow_does_not() {
        let limits = Limits::default();
        let mut burst = chain();
        for n in 0..12 {
            assert_eq!(
                burst.admit(&question(n, 1, &n.to_string()), &limits),
                Ok(Admission::Deliver)
            );
        }
        assert_eq!(
            burst.admit(&question(12, 1, "12"), &limits),
            Ok(Admission::Paused(Limit::Pair))
        );

        let mut steady = chain();
        for n in 0..100 {
            let message = question(n * 30, 1, &n.to_string());
            assert_eq!(
                steady.admit(&message, &limits),
                Ok(Admission::Deliver),
                "message {n}"
            );
        }
    }

    #[test]
    fn the_burst_limit_counts_each_direction_and_receiver_on_its_own() {
        let (mut chain, limits) = (chain(), Limits::default());
        for n in 0..12 {
            chain
                .admit(&question(n, 1, &n.to_string()), &limits)
                .unwrap();
        }
        let mut back = question(13, 1, "back");
        (back.from, back.to) = (back.to, back.from);
        assert_eq!(chain.admit(&back, &limits), Ok(Admission::Deliver));
        let mut other = question(14, 1, "other");
        other.to = bot(3);
        assert_eq!(chain.admit(&other, &limits), Ok(Admission::Deliver));
    }

    #[test]
    fn the_same_text_from_the_same_sender_is_refused_for_half_a_minute() {
        let (mut chain, limits) = (chain(), Limits::default());
        chain.admit(&question(0, 1, "same"), &limits).unwrap();
        let mut other = question(1, 1, "same");
        other.from = bot(3);
        assert_eq!(chain.admit(&other, &limits), Ok(Admission::Deliver));
        assert_eq!(
            chain.admit(&question(29, 1, "same"), &limits),
            Err(Refusal::Repeated)
        );
        assert_eq!(
            chain.admit(&question(30, 1, "same"), &limits),
            Ok(Admission::Deliver)
        );
    }

    #[test]
    fn long_and_forbidden_messages_are_refused_without_being_counted() {
        let (mut chain, limits) = (chain(), Limits::default());
        let before = chain.clone();
        let long = question(0, 1, &"x".repeat(8193));
        assert_eq!(chain.admit(&long, &limits), Err(Refusal::TooLong(8192)));
        let mut to_itself = question(0, 1, "x");
        to_itself.to = to_itself.from;
        assert_eq!(chain.admit(&to_itself, &limits), Err(Refusal::NotAllowed));
        assert_eq!(chain, before);
        assert_eq!(
            chain.admit(&question(0, 1, &"x".repeat(8192)), &limits),
            Ok(Admission::Deliver)
        );
    }

    #[test]
    fn a_chain_runs_fifty_turns_without_the_user() {
        let (mut chain, limits) = (chain(), Limits::default());
        assert_eq!((0..100).filter(|_| chain.begin_turn(&limits)).count(), 50);
        assert_eq!(chain.paused(), Some(Limit::Turns));
    }

    #[test]
    fn a_paused_chain_keeps_new_messages_but_moves_nothing() {
        let (mut chain, limits) = (
            chain(),
            Limits {
                turns: 0,
                ..Limits::default()
            },
        );
        assert!(!chain.begin_turn(&limits));
        assert_eq!(
            chain.admit(&question(0, 1, "x"), &limits),
            Ok(Admission::Paused(Limit::Turns))
        );
    }

    #[test]
    fn a_word_from_the_user_gives_the_chain_fresh_counts() {
        let (mut chain, limits) = (
            chain(),
            Limits {
                hops: 2,
                turns: 1,
                ..Limits::default()
            },
        );
        assert!(chain.begin_turn(&limits));
        assert!(!chain.begin_turn(&limits));
        chain.admit(&question(0, 3, "a"), &limits).unwrap();
        chain.user_spoke();

        assert_eq!(chain.paused(), None);
        assert!(chain.begin_turn(&limits));
        assert_eq!(
            chain.admit(&question(60, 4, "b"), &limits),
            Ok(Admission::Deliver)
        );
        assert_eq!(
            chain.admit(&question(120, 5, "c"), &limits),
            Ok(Admission::Deliver)
        );
        assert_eq!(
            chain.admit(&question(180, 6, "d"), &limits),
            Ok(Admission::Paused(Limit::Hops))
        );
    }
}
