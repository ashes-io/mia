//! Messages between bots and workers. Each is stored first and delivered second, so that it does
//! not matter what its receiver is doing, or whether it runs at all.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use mia_agents::Author;
use mia_domain::{
    Cause, Chain, Delivery, Entry, Event, ItemId, Kind, Limits, Message, MessageId, Mode, Party,
    Receiver, Refusal, Role, Session, SessionId, Step, Verdict,
};
use uuid::Uuid;

use crate::{
    core::{Core, new_id},
    programs::{Program, Sent},
};

/// What waits for one receiver, the oldest first.
#[derive(Default)]
pub struct Waiting {
    pub messages: Vec<MessageId>,
    /// When the first of them was sent.
    pub since: Option<Timestamp>,
    /// Whether any of it is worth waking the receiver for.
    wakes: bool,
}

impl Core {
    /// Sends a message out of a session, from the bot or worker that is at home there.
    pub fn post(
        &mut self,
        sender: SessionId,
        to: Party,
        kind: Kind,
        text: String,
        item: Option<ItemId>,
    ) -> Result<MessageId, Refusal> {
        let session = self.ledger.workbench().session(sender);
        let session = session.ok_or(Refusal::NotAllowed)?;
        let from = match session.role {
            Role::Home(bot) | Role::Run { bot, .. } => Party::Bot(bot),
            Role::Worker { .. } => Party::Worker(sender),
            Role::Direct => return Err(Refusal::NotAllowed),
        };
        // The first message after a word from the user begins a chain.
        let cause = session.cause.unwrap_or_else(|| Cause {
            chain: new_id(),
            hop: 0,
        });
        let message = Message {
            id: self.ledger.next_message_id(),
            chain: cause.chain,
            hop: cause.hop,
            from,
            to,
            kind,
            text,
            item,
            sent_at: self.now(),
            delivery: Delivery::Waiting,
        };
        let id = message.id;
        let limits: Limits = self.setting(Limits::NAME);
        let mut known = self.ledger.workbench().chains.iter();
        let known = known.rfind(|chain| chain.id == cause.chain).cloned();
        let mut chain = known.clone().unwrap_or_else(|| Chain::new(cause.chain));
        match chain.admit(&message, &limits) {
            // What mia has to say in place of a worker must arrive, whatever was sent before.
            Err(_) if matches!(kind, Kind::Report(Verdict::Missing(_))) => {}
            admission => drop(admission?),
        }
        if known.is_none() {
            self.ledger.add(chain);
        } else if let Some(known) = self.ledger.edit::<Chain>(chain.id) {
            *known = chain;
        }
        if let Some(session) = self.ledger.edit::<Session>(sender) {
            session.cause = Some(cause);
        }
        self.ledger.add(message);
        if let Party::Bot(bot) = to {
            // Without a bot nobody will read it, and nobody has to.
            let _ = self.home(bot);
        }
        self.stirred = true;
        Ok(id)
    }

    /// Everything that can be delivered as far as the messages are concerned.
    pub fn waiting_mail(&self) -> HashMap<Party, Waiting> {
        let workbench = self.ledger.workbench();
        let chains = workbench.chains.iter();
        let paused: HashSet<_> = chains
            .filter(|chain| chain.paused().is_some())
            .map(|chain| chain.id)
            .collect();
        let mut mail = HashMap::<Party, Waiting>::new();
        for message in &*workbench.messages {
            if message.delivery == Delivery::Waiting && !paused.contains(&message.chain) {
                let waiting = mail.entry(message.to).or_default();
                waiting.messages.push(message.id);
                waiting.since.get_or_insert(message.sent_at);
                waiting.wakes |= message.kind.wakes();
            }
        }
        mail
    }

    /// What to do now with the mail that waits for a session.
    pub fn next_mail_step(&self, session: &Session, mail: &Waiting) -> Step {
        self.receiver(session).next_step(mail.wakes, self.now())
    }

    /// What there is to know before the agent of a session is given something that is not from
    /// the user.
    pub fn receiver<'a>(&self, session: &'a Session) -> Receiver<'a> {
        let program = self.programs.get(&session.id);
        let profile = self.agent(&session.agent.agent).map(|(_, profile)| profile);
        let capabilities = profile
            .as_ref()
            .and_then(|it| it.capabilities(session.mode));
        Receiver {
            state: &session.state,
            // In Chat mode the user types into mia, where nothing disturbs them.
            has_draft: session.mode == Mode::Terminal && program.is_some_and(Program::has_draft),
            keeps_drafts: capabilities.is_some_and(|it| it.keeps_drafts),
        }
    }

    /// Gives an agent all these messages in one turn.
    pub fn deliver(&mut self, session: SessionId, messages: Vec<MessageId>) {
        let workbench = self.ledger.workbench();
        let letters: Vec<_> = workbench
            .messages
            .iter()
            .filter(|message| messages.contains(&message.id))
            .collect();
        let Some(chain) = what_wakes(&letters).map(|message| message.chain) else {
            return;
        };
        let nonce = Uuid::new_v4().simple().to_string();
        let envelopes: Vec<_> = letters
            .iter()
            .map(|message| {
                let item = message.item.and_then(|item| workbench.item(item));
                let sender = self.name_of(message.from);
                message.envelope(&sender, item.map(|item| item.number), &nonce[..12])
            })
            .collect();

        let limits: Limits = self.setting(Limits::NAME);
        if let Some(chain) = self.ledger.edit::<Chain>(chain)
            && !chain.begin_turn(&limits)
        {
            return;
        }
        self.advance(&messages, Delivery::HandedOver);
        let input = new_id();
        let text = envelopes.join("\n\n");
        self.send(session, Sent::Mail(messages), input, text, Author::Other);
    }

    /// The agent has begun with these messages.
    pub fn delivered(&mut self, session: SessionId, messages: Vec<MessageId>) {
        self.advance(&messages, Delivery::Delivered);
        let read = self.ledger.workbench().messages.iter();
        let read: Vec<_> = read.filter(|it| messages.contains(&it.id)).collect();
        let cause = what_wakes(&read).map(|message| Cause {
            chain: message.chain,
            hop: message.hop + 1,
        });
        if let Some(session) = self.ledger.edit::<Session>(session) {
            session.cause = cause.or(session.cause);
        }
        let entry = Entry::Messages(messages);
        let at = self.now();
        self.ledger.record(session, Event { at, entry });
    }

    /// The user's word begins a new chain, or lets one go on that has reached a limit.
    pub fn user_spoke(&mut self, id: SessionId) {
        let Some(session) = self.ledger.edit::<Session>(id) else {
            return;
        };
        let Some(cause) = session.cause else {
            return;
        };
        match self.ledger.edit::<Chain>(cause.chain) {
            Some(chain) if chain.paused().is_some() => chain.user_spoke(),
            _ => {
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.cause = None;
                }
            }
        }
        self.stirred = true;
    }

    /// Notes how far messages have come. A step that is not possible changes nothing.
    pub fn advance(&mut self, messages: &[MessageId], to: Delivery) {
        for id in messages {
            if let Some(message) = self.ledger.edit::<Message>(*id) {
                let _ = message.delivery.advance(to);
            }
        }
    }

    /// The name under which others know a bot or worker.
    pub fn name_of(&self, party: Party) -> String {
        let workbench = self.ledger.workbench();
        let name = match party {
            Party::Bot(bot) => workbench.bot(bot).map(|bot| bot.name.clone()),
            Party::Worker(session) => workbench.session(session).map(|it| it.title.clone()),
        };
        name.unwrap_or_else(|| "someone who was deleted".into())
    }
}

/// The message that a turn with all of these is mostly about.
fn what_wakes<'a>(messages: &[&'a Message]) -> Option<&'a Message> {
    let mut waking = messages.iter().rev();
    waking.find(|message| message.kind.wakes()).copied()
}
