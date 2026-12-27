use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{ChainId, Message, Party, Words};

/// Keeps bots from talking forever and from doing too much at once. Every value can be changed by
/// the user; `None` on any optional cap means no limit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub text_bytes: usize,
    pub hops: Option<u32>,
    /// Messages from one sender to one receiver within `pair_window`. `None` is no limit.
    pub per_pair: Option<usize>,
    pub pair_window: SignedDuration,
    /// The same text to the same receiver is refused for this long.
    pub repeat_window: SignedDuration,
    /// Agent turns in one chain without a word from the user. `None` is no limit.
    pub turns: Option<u32>,
    /// Tokens that the agents of one bot use in a day, without what came from a cache. Only what
    /// agents report can be counted. `None` is no limit.
    pub tokens_per_day: Option<u64>,
    /// Sessions that work at the same time. Nothing that begins by itself goes beyond this, but
    /// an agent that the user speaks to always answers. `None` is no limit.
    pub sessions: Option<usize>,
    /// Runs that an automation begins within a day unless the user has set the times. Anyone can
    /// comment on a public repository, and each run costs. `None` is no limit.
    pub runs_a_day: Option<u32>,
    /// How long a question may stay open before mia answers in place of whoever was asked. `None`
    /// is no limit.
    pub reply_within: Option<SignedDuration>,
}

impl Limits {
    /// The part of the settings that holds them.
    pub const NAME: &str = "limits";

    pub fn unlimited() -> Self {
        Self {
            text_bytes: usize::MAX,
            hops: None,
            per_pair: None,
            pair_window: SignedDuration::from_mins(5),
            repeat_window: SignedDuration::ZERO,
            turns: None,
            tokens_per_day: None,
            sessions: None,
            runs_a_day: None,
            reply_within: None,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            text_bytes: 512 * 1024,
            hops: Some(5_000),
            per_pair: Some(1_000),
            pair_window: SignedDuration::from_mins(5),
            repeat_window: SignedDuration::from_secs(5),
            turns: Some(10_000),
            tokens_per_day: Some(500_000_000),
            sessions: Some(16),
            runs_a_day: Some(1_000),
            reply_within: Some(SignedDuration::from_hours(168)),
        }
    }
}

/// A limit whose reaching pauses the chain until the user speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Limit {
    Hops,
    Pair,
    Turns,
    Tokens,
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
    #[error("the user has stopped this exchange")]
    Stopped,
}

/// What the work in a session follows from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cause {
    pub chain: ChainId,
    /// The hop of the messages that the session sends now.
    pub hop: u32,
}

impl Cause {
    /// A word of the user or a run, from which a new chain follows as soon as there is a message.
    pub fn new(chain: ChainId) -> Self {
        Self { chain, hop: 0 }
    }
}

/// All that follows from one word of the user or one run of an automation. It counts what has
/// happened since the user last spoke in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chain {
    pub id: ChainId,
    /// What the user has said in it, beginning with the word that it follows from.
    #[serde(default)]
    pub words: Vec<Word>,
    turns: u32,
    /// The hop from which the limit is counted.
    first_hop: u32,
    last_hop: u32,
    recent: Vec<Sent>,
    paused: Option<Limit>,
    /// When it came to its limit.
    #[serde(default)]
    since: Timestamp,
    #[serde(default)]
    stopped: bool,
}

/// Something the user has said to a bot or worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub to: Party,
    #[serde(flatten)]
    pub words: Words,
    pub at: Timestamp,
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
            words: Vec::new(),
            turns: 0,
            first_hop: 0,
            last_hop: 0,
            recent: Vec::new(),
            paused: None,
            since: Timestamp::UNIX_EPOCH,
            stopped: false,
        }
    }

    /// The limit it has reached, until the user speaks.
    pub fn paused(&self) -> Option<Limit> {
        self.paused
    }

    /// When it reached its limit.
    pub fn since(&self) -> Timestamp {
        self.since
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// What the work of an agent follows from when the user speaks to it in this chain.
    pub fn cause(&self) -> Cause {
        Cause {
            chain: self.id,
            hop: self.last_hop,
        }
    }

    /// Takes a new message into account.
    pub fn admit(&mut self, message: &Message, limits: &Limits) -> Result<Admission, Refusal> {
        if self.stopped {
            return Err(Refusal::Stopped);
        }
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

        if limits
            .hops
            .is_some_and(|limit| message.hop.saturating_sub(self.first_hop) > limit)
        {
            self.pause(Limit::Hops, now);
        } else if limits
            .per_pair
            .is_some_and(|limit| sent_to_receiver >= limit)
        {
            self.pause(Limit::Pair, now);
        }
        Ok(self.paused.map_or(Admission::Deliver, Admission::Paused))
    }

    /// An agent is about to start a turn in this chain, whose bot has used `tokens` today.
    /// `false` means it must not.
    pub fn begin_turn(&mut self, tokens: u64, limits: &Limits, now: Timestamp) -> bool {
        if limits.turns.is_some_and(|limit| self.turns >= limit) {
            self.pause(Limit::Turns, now);
        } else if limits.tokens_per_day.is_some_and(|limit| tokens >= limit) {
            self.pause(Limit::Tokens, now);
        }
        if self.paused.is_some() || self.stopped {
            return false;
        }
        self.turns += 1;
        true
    }

    fn pause(&mut self, limit: Limit, now: Timestamp) {
        if self.paused.is_none() {
            self.paused = Some(limit);
            self.since = now;
        }
    }

    /// The user lets it go on with fresh counts, whatever kept it from that.
    pub fn go_on(&mut self) {
        *self = Self {
            words: std::mem::take(&mut self.words),
            first_hop: self.last_hop,
            last_hop: self.last_hop,
            ..Self::new(self.id)
        };
    }

    /// Any word from the user lets it go on.
    pub fn user_spoke(&mut self, word: Word) {
        self.go_on();
        self.words.push(word);
    }

    /// Nothing is said in it any more until the user speaks.
    pub fn stop(&mut self) {
        self.paused = None;
        self.stopped = true;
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
        Party::Bot(crate::Space::without_project(Uuid::from_u128(n).into()))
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

    fn word(text: &str) -> Word {
        Word {
            to: bot(1),
            words: text.into(),
            at: Timestamp::UNIX_EPOCH,
        }
    }

    /// Begins a turn of a bot that has used no tokens yet.
    fn begin_turn(chain: &mut Chain, limits: &Limits) -> bool {
        chain.begin_turn(0, limits, Timestamp::UNIX_EPOCH + 5.seconds())
    }

    fn tight_limits() -> Limits {
        Limits {
            text_bytes: 8 * 1024,
            hops: Some(24),
            per_pair: Some(12),
            pair_window: SignedDuration::from_mins(5),
            repeat_window: SignedDuration::from_secs(30),
            turns: Some(50),
            tokens_per_day: None,
            sessions: Some(4),
            runs_a_day: Some(50),
            reply_within: Some(SignedDuration::from_hours(24)),
        }
    }

    #[test]
    fn the_defaults_are_high_and_unlimited_roundtrips_and_never_pauses() {
        let limits = Limits::default();
        assert_eq!(
            (limits.hops, limits.per_pair, limits.turns),
            (Some(5_000), Some(1_000), Some(10_000))
        );
        assert_eq!(limits.sessions, Some(16));
        assert_eq!(limits.runs_a_day, Some(1_000));
        assert_eq!(limits.pair_window, SignedDuration::from_secs(300));
        assert_eq!(limits.repeat_window, SignedDuration::from_secs(5));
        assert_eq!(limits.text_bytes, 512 * 1024);
        assert_eq!(limits.tokens_per_day, Some(500_000_000));
        assert_eq!(limits.reply_within, Some(SignedDuration::from_hours(168)));

        let legacy: Limits = serde_json::from_value(serde_json::json!({"sessions": 3})).unwrap();
        assert_eq!(legacy.sessions, Some(3));
        assert_eq!(legacy.turns, Some(10_000));

        let unlimited = Limits::unlimited();
        let stored = serde_json::to_value(&unlimited).unwrap();
        let restored: Limits = serde_json::from_value(stored).unwrap();
        assert_eq!(restored.hops, None);
        assert_eq!(restored.per_pair, None);
        assert_eq!(restored.turns, None);
        assert_eq!(restored.tokens_per_day, None);
        assert_eq!(restored.sessions, None);
        assert_eq!(restored.runs_a_day, None);
        assert_eq!(restored.reply_within, None);

        let mut chain = chain();
        for n in 0..50 {
            assert!(chain.begin_turn(u64::MAX, &unlimited, Timestamp::UNIX_EPOCH));
            assert_eq!(
                chain.admit(&question(0, n + 1, "same"), &unlimited),
                Ok(Admission::Deliver)
            );
        }
    }

    #[test]
    fn two_bots_that_answer_each_other_forever_are_paused_at_the_hop_limit() {
        let (mut chain, limits) = (chain(), tight_limits());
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
        let limits = tight_limits();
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
        let (mut chain, limits) = (chain(), tight_limits());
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
        let (mut chain, limits) = (chain(), tight_limits());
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
        let (mut chain, limits) = (chain(), tight_limits());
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
        let (mut chain, limits) = (chain(), tight_limits());
        assert_eq!(
            (0..100).filter(|_| begin_turn(&mut chain, &limits)).count(),
            50
        );
        assert_eq!(chain.paused(), Some(Limit::Turns));
        assert_eq!(chain.since(), Timestamp::UNIX_EPOCH + 5.seconds());
    }

    #[test]
    fn a_paused_chain_keeps_new_messages_but_moves_nothing() {
        let (mut chain, limits) = (
            chain(),
            Limits {
                turns: Some(0),
                ..tight_limits()
            },
        );
        assert!(!begin_turn(&mut chain, &limits));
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
                hops: Some(2),
                turns: Some(1),
                ..tight_limits()
            },
        );
        assert!(begin_turn(&mut chain, &limits));
        assert!(!begin_turn(&mut chain, &limits));
        chain.admit(&question(0, 3, "a"), &limits).unwrap();
        chain.user_spoke(word("Go on"));

        assert_eq!(chain.paused(), None);
        assert_eq!(
            (chain.cause().hop, &chain.words[..]),
            (3, &[word("Go on")][..])
        );
        assert!(begin_turn(&mut chain, &limits));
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

    #[test]
    fn a_bot_that_has_used_its_tokens_begins_no_turn_until_the_user_lets_it() {
        let mut limits = tight_limits();
        let mut chain = chain();
        assert!(chain.begin_turn(u64::MAX, &limits, Timestamp::UNIX_EPOCH));
        limits.tokens_per_day = Some(1000);
        assert!(chain.begin_turn(999, &limits, Timestamp::UNIX_EPOCH));
        assert!(!chain.begin_turn(1000, &limits, Timestamp::UNIX_EPOCH));
        assert_eq!(chain.paused(), Some(Limit::Tokens));
        chain.go_on();
        assert!(chain.begin_turn(0, &limits, Timestamp::UNIX_EPOCH));
    }

    #[test]
    fn nothing_is_said_in_a_stopped_chain_before_the_user_speaks() {
        let (mut chain, limits) = (chain(), tight_limits());
        chain.stop();
        assert!(!begin_turn(&mut chain, &limits));
        let refused = chain.admit(&question(0, 1, "a"), &limits);
        assert_eq!(refused, Err(Refusal::Stopped));
        // It is over, so there is nothing for the user to decide about it.
        assert_eq!(chain.paused(), None);
        chain.user_spoke(word("Once more"));
        assert!(begin_turn(&mut chain, &limits));
        let sent = chain.admit(&question(0, 1, "a"), &limits);
        assert_eq!(sent, Ok(Admission::Deliver));
    }
}
