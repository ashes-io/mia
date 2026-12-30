//! Messages between bots and workers. Each is stored first and delivered second, so that it does
//! not matter what its receiver is doing, or whether it runs at all.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use mia_agents::{Author, Input};
use mia_domain::{
    Admission, Cause, Chain, ChainId, Delivery, Entry, Event, ItemId, Kind, Limits, MailStep,
    Message, MessageId, Mission, Mode, Outcome, Party, Receiver, Refusal, Session, SessionId,
    SessionState,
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

/// A message that is stored, and whether its chain lets it move.
pub struct Posted {
    pub id: MessageId,
    pub admission: Admission,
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
    ) -> Result<Posted, Refusal> {
        let session = self.ledger.workbench().session(sender);
        let session = session.ok_or(Refusal::NotAllowed)?;
        let from = session.speaks_for().ok_or(Refusal::NotAllowed)?;
        let cause = match kind {
            // An answer belongs to its question, whatever the session has heard of since.
            Kind::Reply { to, .. } => self.ledger.workbench().message(to).map(Message::cause),
            _ => session.cause,
        };
        let cause = cause.unwrap_or_else(|| Cause::new(new_id()));
        let begins_chain = self.chain(cause.chain).is_none();
        let posted = self.store(from, to, kind, text, item, cause)?;
        if begins_chain {
            // It follows from the last thing that the user has said here.
            let program = self.programs.get_mut(&sender);
            let word = program.and_then(|program| program.word.take());
            if let Some(chain) = self.ledger.edit::<Chain>(cause.chain) {
                chain.words.extend(word);
            }
            if let Some(session) = self.ledger.edit::<Session>(sender) {
                session.cause = Some(cause);
            }
        }
        Ok(posted)
    }

    /// Stores a message that follows from `cause`, if its chain admits it.
    pub fn store(
        &mut self,
        from: Party,
        to: Party,
        kind: Kind,
        text: String,
        item: Option<ItemId>,
        cause: Cause,
    ) -> Result<Posted, Refusal> {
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
        let known = self.chain(cause.chain).cloned();
        let is_known = known.is_some();
        let mut chain = known.unwrap_or_else(|| Chain::new(cause.chain));
        let mission = self.ledger.workbench().mission_about(&message);
        if mission.is_some() && chain.paused().is_none() && !chain.is_stopped() {
            // A mission has limits of its own.
            chain.go_on();
        }
        let admission = match chain.admit(&message, &limits) {
            // What mia itself has to say must arrive, whatever was sent before.
            Err(_) if kind.is_automatic() => Admission::Deliver,
            admission => admission?,
        };
        if !is_known {
            self.ledger.add(chain);
        } else if let Some(known) = self.ledger.edit::<Chain>(chain.id) {
            *known = chain;
        }
        self.ledger.add(message);
        if let Party::Bot(space) = to {
            // Without a bot nobody will read it, and nobody has to.
            let _ = self.home(space);
        }
        self.stirred = true;
        Ok(Posted { id, admission })
    }

    pub fn chain(&self, id: ChainId) -> Option<&Chain> {
        let mut chains = self.ledger.workbench().chains.iter();
        chains.rfind(|chain| chain.id == id)
    }

    /// Everything that can be delivered as far as the messages are concerned, keyed by the exact
    /// receiving session so sibling lines in one space never race on the same bucket.
    pub fn waiting_mail(&self) -> HashMap<SessionId, Waiting> {
        let workbench = self.ledger.workbench();
        let chains = workbench.chains.iter();
        let paused: HashSet<_> = chains
            .filter(|chain| chain.paused().is_some())
            .map(|chain| chain.id)
            .collect();
        let may_go_on = |message: &Message| {
            let mission = workbench.mission_about(message);
            !paused.contains(&message.chain) && mission.is_none_or(Mission::is_at_work)
        };
        let mut mail = HashMap::<SessionId, Waiting>::new();
        for message in workbench.messages.iter() {
            if message.delivery == Delivery::Waiting
                && may_go_on(message)
                && let Some(recipient) = self.reader(message.to)
            {
                let waiting = mail.entry(recipient).or_default();
                waiting.messages.push(message.id);
                waiting.since.get_or_insert(message.sent_at);
                waiting.wakes |= message.kind.wakes();
            }
        }
        mail
    }

    /// What to do now with the mail that waits for a session.
    pub fn next_mail_step(&self, session: &Session, mail: &Waiting) -> MailStep {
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
        // That the user has stopped one chain is no reason to keep back the mail of another.
        let was_stopped = session.cause.and_then(|cause| self.chain(cause.chain));
        let is_free = session.state == SessionState::Idle(Some(Outcome::Interrupted))
            && was_stopped.is_some_and(Chain::is_stopped);
        let state = if is_free {
            &SessionState::Idle(None)
        } else {
            &session.state
        };
        Receiver {
            state,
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
        let Some(waking) = what_wakes(&letters) else {
            return;
        };
        let chain = waking.chain;
        let mission = workbench.mission_about(waking).map(|mission| mission.id);
        let nonce = Uuid::new_v4().simple().to_string();
        let envelopes: Vec<_> = letters
            .iter()
            .map(|message| {
                let item = message.item.and_then(|item| workbench.item(item));
                let sender = self.name_of(message.from);
                message.envelope(&sender, item.map(|item| item.number), &nonce[..12])
            })
            .collect();

        let unread = self.unread_note(session);
        let limits: Limits = self.setting(Limits::NAME);
        let bot = workbench.session(session).and_then(Session::bot);
        let tokens = bot.map_or(0, |bot| self.tokens_today(bot));
        let now = self.now();
        let may_begin = if let Some(mission) = mission {
            let mission = self.ledger.edit::<Mission>(mission);
            mission.is_none_or(|mission| mission.begin_turn(now))
        } else {
            let chain = self.ledger.edit::<Chain>(chain);
            chain.is_none_or(|chain| chain.begin_turn(tokens, &limits, now))
        };
        if !may_begin {
            // What else has come may still be delivered without the messages of this chain.
            self.stirred = true;
            return;
        }
        self.advance(&messages, Delivery::HandedOver);
        let memory = self.take_memory_freshness_note(session);
        let text = envelopes.join("\n\n") + &unread + &memory;
        let input = Input::new(new_id(), text, Author::Other);
        self.send(session, Sent::Mail(messages), input);
    }

    /// The agent has begun with these messages.
    pub fn delivered(&mut self, session: SessionId, messages: Vec<MessageId>) {
        self.advance(&messages, Delivery::Delivered);
        let read = self.ledger.workbench().messages.iter();
        let read: Vec<_> = read.filter(|it| messages.contains(&it.id)).collect();
        let waking = what_wakes(&read).map(|message| message.id);
        if let Some(program) = self.programs.get_mut(&session) {
            let questions = read.iter().filter(|it| it.kind == Kind::Question);
            program.questions.extend(questions.map(|it| it.id));
        }
        if let Some(waking) = waking {
            self.begins_with(session, waking);
        }
        let event = Event::new(self.now(), Entry::Messages(messages));
        self.record(session, event);
    }

    /// Whatever a session does from now on follows from this message.
    pub fn begins_with(&mut self, session: SessionId, message: MessageId) {
        let cause = self.ledger.workbench().message(message).map(Message::cause);
        if let Some(session) = self.ledger.edit::<Session>(session) {
            session.cause = cause.or(session.cause);
        }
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
            Party::Bot(space) => workbench.bot(space.bot).map(|bot| bot.name.clone()),
            Party::Session(session) => workbench
                .session(session)
                .and_then(Session::bot)
                .and_then(|bot| workbench.bot(bot))
                .map(|bot| bot.name.clone()),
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
