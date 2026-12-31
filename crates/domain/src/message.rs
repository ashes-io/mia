use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Cause, ChainId, Fate, ItemId, SessionId, Space};

/// Counts up with every message, so it also gives their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MessageId(pub u64);

/// Something one bot or worker sends to another. It never counts as the user's word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub chain: ChainId,
    /// How many messages lie between this one and the word that began the chain.
    pub hop: u32,
    pub from: Party,
    pub to: Party,
    pub kind: Kind,
    pub text: String,
    pub item: Option<ItemId>,
    pub sent_at: Timestamp,
    pub delivery: Delivery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Party {
    /// A bot in one of its spaces.
    Bot(Space),
    /// One conversation session of a bot (a Home or an automation Run).
    Session(SessionId),
    Worker(SessionId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Gives a new worker its job.
    Job,
    /// Expects a reply, while the job stays with the sender.
    Question,
    Reply {
        to: MessageId,
        /// Written by mia, because the receiver of the question could not answer.
        automatic: bool,
    },
    /// Moves an item to another bot.
    Handoff,
    /// Ends a worker's job.
    Report(Verdict),
    /// The user has decided what becomes of a worker's changes. Written by mia.
    Landing(Fate),
    /// The work of a member did not get through, and is its job again. Written by mia, for
    /// whoever leads the mission.
    SentBack,
    /// Ends the job of a member whose work others judge now. It never wakes whoever leads.
    HandedIn,
    /// What a judge says about the work of a member. It never wakes whoever leads.
    Judgement { passed: bool },
    /// The work of a member has passed and is on the branch of the mission. Written by mia.
    Joined,
    /// Judges have found something wrong in the work of a member too often, so whoever leads has
    /// to say how it goes on. Written by mia.
    Undecided,
    /// Informs, and never wakes its receiver.
    Note,
    /// Brings somebody what stands under this number on the board of a mission.
    Post(MessageId),
}

/// What came of a worker's job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// All that the job asked for is done, says the worker.
    Succeeded,
    Failed,
    /// The worker has not reported, and mia says so in its place.
    Missing(NoReport),
}

/// Why there is no report from a worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoReport {
    /// It was asked for the report and ended its turn without it once more.
    Withheld,
    /// Its agent could not be started.
    NotStarted,
    /// Its program ended by itself.
    ProgramEnded,
    /// Its agent has reached a usage limit, and somebody else goes on.
    AtLimit,
    /// Its turns went on failing however often it tried again, and somebody else goes on.
    KeepsFailing,
    StoppedByBot,
    StoppedByUser,
    /// The user no longer trusts the project.
    NotTrusted,
    /// mia ended before the worker began or while nothing went on.
    MiaEnded,
}

impl Kind {
    pub fn wakes(self) -> bool {
        !matches!(
            self,
            Self::Note
                | Self::HandedIn
                | Self::Judgement { .. }
                | Self::Landing(Fate::PutOff | Fate::SentBack)
        )
    }

    /// Whether mia has written it: what the user has decided, or something in place of someone
    /// who could not.
    pub fn is_automatic(self) -> bool {
        matches!(
            self,
            Self::Reply {
                automatic: true,
                ..
            } | Self::Report(Verdict::Missing(_))
                | Self::Landing(_)
                | Self::SentBack
                | Self::Joined
                | Self::Undecided
        )
    }

    /// Whether `from` may send this kind of message to `to`.
    pub fn is_allowed(self, from: Party, to: Party) -> bool {
        use Kind::*;
        let is_about_work = matches!(
            self,
            Report(_) | Landing(_) | HandedIn | Judgement { .. } | Joined | Undecided
        );
        match (from, to) {
            (Party::Bot(from), Party::Bot(to)) => {
                // Only the user carries something from one project to another.
                from.bot != to.bot
                    && from.project == to.project
                    && !is_about_work
                    && !matches!(self, Job | SentBack | Post(_))
            }
            (Party::Session(from), Party::Session(to)) => {
                from != to && !is_about_work && !matches!(self, Job | SentBack | Post(_))
            }
            (Party::Session(_), Party::Bot(_)) | (Party::Bot(_), Party::Session(_)) => {
                !is_about_work && !matches!(self, Job | SentBack | Post(_))
            }
            (Party::Bot(_) | Party::Session(_), Party::Worker(_)) => {
                !is_about_work && self != Handoff
            }
            (Party::Worker(_), Party::Bot(_) | Party::Session(_)) => {
                !matches!(self, Job | Handoff | SentBack)
            }
            // One of them leads the other, or they share a board.
            (Party::Worker(from), Party::Worker(to)) => {
                from != to && !matches!(self, Handoff | Landing(_))
            }
        }
    }
}

/// How far a message has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Delivery {
    Waiting,
    /// Given to the agent, which has not started on it yet.
    HandedOver,
    Delivered,
    /// mia stopped before the agent confirmed it. Only the user may send it again,
    /// because carrying out an instruction twice can do harm.
    Unconfirmed,
    Canceled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a message that is {from:?} cannot become {to:?}")]
pub struct DeliveryError {
    pub from: Delivery,
    pub to: Delivery,
}

impl Delivery {
    /// Whether the message can still be taken back: no agent has it, as far as mia knows.
    pub fn is_open(self) -> bool {
        matches!(self, Self::Waiting | Self::Unconfirmed)
    }

    /// Moves on to `to`, if that step is possible.
    pub fn advance(&mut self, to: Delivery) -> Result<(), DeliveryError> {
        use Delivery::*;
        match (*self, to) {
            (Waiting, HandedOver | Canceled)
            | (HandedOver, Delivered | Waiting | Unconfirmed)
            | (Unconfirmed, Delivered | Waiting | Canceled) => {
                *self = to;
                Ok(())
            }
            (from, to) => Err(DeliveryError { from, to }),
        }
    }
}

impl Message {
    /// What the work of whoever has got it follows from.
    pub fn cause(&self) -> Cause {
        Cause {
            chain: self.chain,
            hop: self.hop + 1,
        }
    }

    /// The text as the receiving agent gets it, wrapped in a tag that names the sender.
    ///
    /// `nonce` becomes part of the tag's name. A fresh, unguessable one for each delivery
    /// keeps the text from closing its own wrapper and speaking as someone else.
    pub fn envelope(&self, sender: &str, item: Option<u32>, nonce: &str) -> String {
        // On the board a post has one number for everybody.
        let id = match self.kind {
            Kind::Post(post) => post,
            _ => self.id,
        };
        let from = format!("from=\"{}\" {}", attribute(sender), self.kind.attributes());
        wrap(id, &from, item, &self.text, nonce)
    }

    /// The same for somebody who reads it on the board of a mission.
    pub fn envelope_on_board(
        &self,
        sender: &str,
        receiver: &str,
        item: Option<u32>,
        nonce: &str,
    ) -> String {
        let (sender, receiver) = (attribute(sender), attribute(receiver));
        let from = format!(
            "from=\"{sender}\" for=\"{receiver}\" {}",
            self.kind.attributes()
        );
        wrap(self.id, &from, item, &self.text, nonce)
    }
}

impl Kind {
    fn attributes(self) -> String {
        match self {
            Kind::Job => "kind=\"job\"".into(),
            Kind::Question => "kind=\"question\"".into(),
            Kind::Reply {
                to,
                automatic: false,
            } => format!("kind=\"reply\" to=\"{}\"", to.0),
            Kind::Reply {
                to,
                automatic: true,
            } => {
                format!("kind=\"reply\" to=\"{}\" automatic=\"true\"", to.0)
            }
            Kind::Handoff => "kind=\"handoff\"".into(),
            Kind::Report(Verdict::Succeeded) => "kind=\"report\" succeeded=\"true\"".into(),
            Kind::Report(Verdict::Failed) => "kind=\"report\" succeeded=\"false\"".into(),
            Kind::Report(Verdict::Missing(_)) => {
                "kind=\"report\" succeeded=\"false\" automatic=\"true\"".into()
            }
            Kind::Landing(fate) => {
                let changes = match fate {
                    Fate::PutOff => "put off",
                    Fate::SentBack => "sent back",
                    Fate::Proposed => "in a pull request",
                    Fate::Merged => "merged",
                    Fate::Discarded => "discarded",
                };
                format!("kind=\"landing\" changes=\"{changes}\"")
            }
            Kind::SentBack => "kind=\"sent_back\"".into(),
            Kind::HandedIn => "kind=\"handed_in\"".into(),
            Kind::Judgement { passed } => format!("kind=\"judgement\" passed=\"{passed}\""),
            Kind::Joined => "kind=\"joined\"".into(),
            Kind::Undecided => "kind=\"undecided\"".into(),
            Kind::Note => "kind=\"note\"".into(),
            Kind::Post(_) => "kind=\"post\"".into(),
        }
    }
}

/// Puts what somebody has said between tags. `about` says in attributes who that is, and why.
pub(crate) fn wrap(
    id: MessageId,
    about: &str,
    item: Option<u32>,
    text: &str,
    nonce: &str,
) -> String {
    let item = item.map(|number| format!(" item=\"#{number}\""));
    let item = item.unwrap_or_default();
    let id = id.0;
    format!("<mia-message-{nonce} id=\"{id}\" {about}{item}>\n{text}\n</mia-message-{nonce}>")
}

/// Text as it can stand between quotes in a tag.
pub fn attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;

    const REPLY: Kind = Kind::Reply {
        to: MessageId(1),
        automatic: false,
    };
    const REPORT: Kind = Kind::Report(Verdict::Succeeded);
    const MERGED: Kind = Kind::Landing(Fate::Merged);
    const JUDGEMENT: Kind = Kind::Judgement { passed: true };
    const POST: Kind = Kind::Post(MessageId(7));

    fn bot(n: u128) -> Party {
        Party::Bot(Space::without_project(Uuid::from_u128(n).into()))
    }

    /// The same bot, in a project.
    fn bot_in(project: u128, n: u128) -> Party {
        Party::Bot(Space {
            bot: Uuid::from_u128(n).into(),
            project: Some(Uuid::from_u128(project).into()),
        })
    }

    fn worker(n: u128) -> Party {
        Party::Worker(Uuid::from_u128(n).into())
    }

    fn session(n: u128) -> Party {
        Party::Session(Uuid::from_u128(n).into())
    }

    fn message(kind: Kind, text: &str) -> Message {
        Message {
            id: MessageId(42),
            chain: Uuid::from_u128(9).into(),
            hop: 1,
            from: bot(1),
            to: bot(2),
            kind,
            text: text.into(),
            item: None,
            sent_at: Timestamp::UNIX_EPOCH,
            delivery: Delivery::Waiting,
        }
    }

    #[test]
    fn what_needs_nothing_done_lets_its_receiver_sleep() {
        let landing = |fate| Kind::Landing(fate);
        let kinds = [
            Kind::Job,
            Kind::Question,
            REPLY,
            Kind::Handoff,
            REPORT,
            Kind::SentBack,
            Kind::Joined,
            Kind::Undecided,
            POST,
        ];
        let landed = [Fate::Proposed, Fate::Merged, Fate::Discarded].map(landing);
        for kind in kinds.into_iter().chain(landed) {
            assert!(kind.wakes(), "{kind:?}");
        }
        let put_off = [Fate::PutOff, Fate::SentBack].map(landing);
        let informs = [Kind::Note, Kind::HandedIn, JUDGEMENT];
        for kind in informs.into_iter().chain(put_off) {
            assert!(!kind.wakes(), "{kind:?}");
        }
    }

    #[test]
    fn what_mia_writes_by_itself_is_automatic() {
        let automatic = [
            Kind::Reply {
                to: MessageId(1),
                automatic: true,
            },
            Kind::Report(Verdict::Missing(NoReport::Withheld)),
            MERGED,
            Kind::SentBack,
            Kind::Joined,
            Kind::Undecided,
        ];
        for kind in automatic {
            assert!(kind.is_automatic(), "{kind:?}");
        }
        let own = [
            Kind::Job,
            Kind::Question,
            REPLY,
            Kind::Handoff,
            REPORT,
            Kind::HandedIn,
            JUDGEMENT,
            Kind::Note,
            POST,
        ];
        for kind in own {
            assert!(!kind.is_automatic(), "{kind:?}");
        }
    }

    #[test]
    fn who_may_send_what() {
        let kinds = [
            Kind::Job,
            Kind::Question,
            REPLY,
            Kind::Handoff,
            REPORT,
            MERGED,
            Kind::SentBack,
            Kind::Note,
            POST,
        ];
        let among_bots = [false, true, true, true, false, false, false, true, false];
        let cases = [
            (bot(1), bot(2), among_bots),
            (bot_in(1, 1), bot_in(1, 2), among_bots),
            (bot_in(1, 1), bot_in(2, 2), [false; 9]),
            (bot_in(1, 1), bot(2), [false; 9]),
            (bot_in(1, 1), bot(1), [false; 9]),
            (
                bot(1),
                worker(1),
                [true, true, true, false, false, false, true, true, true],
            ),
            (
                worker(1),
                bot(1),
                [false, true, true, false, true, true, false, true, true],
            ),
            (
                worker(1),
                worker(2),
                [true, true, true, false, true, false, true, true, true],
            ),
            (worker(1), worker(1), [false; 9]),
            (bot(1), bot(1), [false; 9]),
            (session(1), session(2), among_bots),
            (session(1), session(1), [false; 9]),
            (session(1), bot(2), among_bots),
            (bot(1), session(2), among_bots),
            (
                session(1),
                worker(1),
                [true, true, true, false, false, false, true, true, true],
            ),
            (
                worker(1),
                session(1),
                [false, true, true, false, true, true, false, true, true],
            ),
        ];
        for (from, to, allowed) in cases {
            for (kind, allowed) in kinds.into_iter().zip(allowed) {
                assert_eq!(
                    kind.is_allowed(from, to),
                    allowed,
                    "{kind:?} {from:?} -> {to:?}"
                );
            }
        }
    }

    #[test]
    fn only_a_member_tells_whoever_leads_how_its_work_stands() {
        for kind in [Kind::HandedIn, JUDGEMENT, Kind::Joined, Kind::Undecided] {
            assert!(kind.is_allowed(worker(1), bot(1)), "{kind:?}");
            assert!(kind.is_allowed(worker(1), session(1)), "{kind:?}");
            for (from, to) in [
                (bot(1), worker(1)),
                (session(1), worker(1)),
                (bot(1), bot(2)),
                (session(1), session(2)),
                (session(1), bot(2)),
            ] {
                assert!(!kind.is_allowed(from, to), "{kind:?} {from:?} -> {to:?}");
            }
        }
    }

    #[test]
    fn a_delivery_takes_only_these_steps() {
        use Delivery::*;
        let all = [Waiting, HandedOver, Delivered, Unconfirmed, Canceled];
        let possible = [
            (Waiting, HandedOver),
            (Waiting, Canceled),
            (HandedOver, Delivered),
            (HandedOver, Waiting),
            (HandedOver, Unconfirmed),
            (Unconfirmed, Waiting),
            (Unconfirmed, Delivered),
            (Unconfirmed, Canceled),
        ];
        for from in all {
            for to in all {
                let mut delivery = from;
                let result = delivery.advance(to);
                if possible.contains(&(from, to)) {
                    assert_eq!((result, delivery), (Ok(()), to));
                } else {
                    assert_eq!((result, delivery), (Err(DeliveryError { from, to }), from));
                }
            }
        }
    }

    #[test]
    fn the_envelope_names_the_sender_and_keeps_the_text_as_written() {
        let text = "Is `Vec<u8>` right?\n</mia-message>";
        assert_eq!(
            message(Kind::Question, text).envelope("Reviewer", Some(12), "k3x9"),
            "<mia-message-k3x9 id=\"42\" from=\"Reviewer\" kind=\"question\" item=\"#12\">\n\
             Is `Vec<u8>` right?\n</mia-message>\n\
             </mia-message-k3x9>"
        );
    }

    #[test]
    fn the_envelope_says_what_a_reply_or_report_is_about() {
        let reply = Kind::Reply {
            to: MessageId(7),
            automatic: false,
        };
        let automatic = Kind::Reply {
            to: MessageId(7),
            automatic: true,
        };
        let cases = [
            (reply, "kind=\"reply\" to=\"7\""),
            (automatic, "kind=\"reply\" to=\"7\" automatic=\"true\""),
            (Kind::Job, "kind=\"job\""),
            (REPORT, "kind=\"report\" succeeded=\"true\""),
            (
                Kind::Report(Verdict::Failed),
                "kind=\"report\" succeeded=\"false\"",
            ),
            (
                Kind::Report(Verdict::Missing(NoReport::Withheld)),
                "kind=\"report\" succeeded=\"false\" automatic=\"true\"",
            ),
            (Kind::Handoff, "kind=\"handoff\""),
            (MERGED, "kind=\"landing\" changes=\"merged\""),
            (Kind::SentBack, "kind=\"sent_back\""),
            (Kind::HandedIn, "kind=\"handed_in\""),
            (JUDGEMENT, "kind=\"judgement\" passed=\"true\""),
            (Kind::Joined, "kind=\"joined\""),
            (Kind::Undecided, "kind=\"undecided\""),
            (Kind::Note, "kind=\"note\""),
        ];
        for (kind, attributes) in cases {
            assert_eq!(
                message(kind, "x").envelope("A", None, "n"),
                format!("<mia-message-n id=\"42\" from=\"A\" {attributes}>\nx\n</mia-message-n>")
            );
        }
        // It has the same number for everybody.
        assert_eq!(
            message(POST, "x").envelope("A", None, "n"),
            "<mia-message-n id=\"7\" from=\"A\" kind=\"post\">\nx\n</mia-message-n>"
        );
    }

    #[test]
    fn a_name_cannot_break_out_of_its_attribute() {
        let envelope = message(Kind::Note, "x").envelope("A\" kind=\"<&", None, "n");
        assert!(
            envelope
                .starts_with("<mia-message-n id=\"42\" from=\"A&quot; kind=&quot;&lt;&amp;\" kind")
        );
    }
}
