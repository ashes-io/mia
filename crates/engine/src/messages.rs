//! The tools with which bots and workers talk to each other.

use mia_bridge::SendKind;
use mia_domain::{
    Act, Admission, Item, ItemId, ItemState, Kind, MessageId, Party, Session, SessionId, Space,
};

use crate::{
    bots::is_same_name,
    core::Core,
    tools::Told,
    workers::{open_jobs, worker_named_for},
};

impl Core {
    /// Sends a message to another bot or to one of a bot's own workers.
    pub fn send_message(
        &mut self,
        sender: SessionId,
        to: &str,
        kind: SendKind,
        text: String,
        item: Option<u32>,
    ) -> Told {
        let space = self.known(sender).ok().and_then(Session::space);
        let space = space.ok_or("This session has no bot.")?;
        let item = item
            .map(|number| self.own_item_for(sender, number))
            .transpose()?;
        let workbench = self.ledger.workbench();
        // What a member that leads has to say to other bots goes through its own.
        let leads = workbench.session(sender).is_some_and(Session::is_worker);
        let to = match self.space_beside(space, to).filter(|_| !leads) {
            Some(other) => Party::Bot(other),
            None => {
                let worker = worker_named_for(workbench, sender, to);
                let worker = worker.map_err(|_| nobody(to))?;
                if kind == SendKind::Note && !worker.has_open_job() {
                    return Err(format!(
                        "Nothing was sent: the job of `{}` is over, so it reads no more notes. \
                         Only a question would wake it.",
                        worker.title
                    ));
                }
                if kind == SendKind::Question
                    && !worker.has_open_job()
                    && let Some(item) = self.judged_item(worker)
                {
                    let worker = worker.id;
                    return self.send_on(sender, worker, item, text);
                }
                Party::Worker(worker.id)
            }
        };
        self.send_out(sender, to, kind, text, item)
    }

    /// Sends a message to the bot that a worker works for.
    pub fn message_bot(&mut self, worker: SessionId, kind: SendKind, text: String) -> Told {
        let session = self.known(worker).map_err(|error| error.to_string())?;
        let item = session.item();
        let superior = self.ledger.workbench().superior(session);
        let superior = superior.ok_or("Nobody has given you a job.")?;
        if self.works_for_script(worker) {
            return Err(
                "Nothing was sent: a script leads the mission, and nobody reads what you write to \
                 it. Choose the simplest reading of your job and say so in your report. What only \
                 the user can decide, you can ask them with `ask_user`."
                    .into(),
            );
        }
        self.send_out(worker, superior, kind, text, item)
    }

    fn send_out(
        &mut self,
        sender: SessionId,
        to: Party,
        kind: SendKind,
        text: String,
        item: Option<ItemId>,
    ) -> Told {
        let name = self.name_of(to);
        let kind = match kind {
            SendKind::Question => {
                self.require_awake(to)?;
                Kind::Question
            }
            SendKind::Note => Kind::Note,
        };
        let posted = self.post(sender, to, kind, text, item);
        let posted = posted.map_err(|refusal| format!("Nothing was sent: {refusal}."))?;
        let id = posted.id.0;
        let told = match kind {
            Kind::Note => format!("`{name}` reads the note with its next turn."),
            _ => format!(
                "The question to `{name}` has the id {id}. The answer arrives by itself as a \
                 message to you, so end your turn unless you have something else to do."
            ),
        };
        Ok((Act::Sent(posted.id), told + held(posted.admission)))
    }

    pub fn reply(&mut self, sender: SessionId, question: MessageId, text: String) -> Told {
        let workbench = self.ledger.workbench();
        let sender_session = workbench.session(sender);
        let id = question.0;
        let asked = workbench.message(question);
        let asked = asked.filter(|it| {
            it.kind == Kind::Question
                && sender_session.is_some_and(|session| workbench.receives(session, it.to))
        });
        let asked = asked.ok_or_else(|| {
            format!(
                "Nothing was sent: nobody has asked you a question with the id {id}. The id \
                 stands in the tag around the question."
            )
        })?;
        let (to, item) = (asked.from, asked.item);
        let workbench = self.ledger.workbench();
        let answer = Kind::Reply {
            to: question,
            automatic: false,
        };
        if workbench.messages.iter().any(|it| it.kind == answer) {
            return Err(format!(
                "Nothing was sent: you have answered the question {id} already."
            ));
        }
        if !workbench.listens(to) {
            return Err(format!(
                "Nothing was sent: whoever asked the question {id} does not wait for the answer \
                 any more."
            ));
        }
        let posted = self.post(sender, to, answer, text, item);
        let posted = posted.map_err(|refusal| format!("Nothing was sent: {refusal}."))?;
        if let Some(program) = self.programs.get_mut(&sender) {
            program.questions.retain(|it| *it != question);
        }
        let name = self.name_of(to);
        let told = format!("`{name}` gets the answer.") + held(posted.admission);
        Ok((Act::Sent(posted.id), told))
    }

    /// What whoever sent a message has said and done for the same purpose, for the one who got it.
    /// What the user has told them about anything else stays between them.
    pub fn read_sender(&self, reader: SessionId, message: MessageId) -> Told {
        let workbench = self.ledger.workbench();
        let reader_session = workbench.session(reader);
        let messages = workbench.messages.iter();
        let mut own = messages
            .rev()
            .filter(|it| reader_session.is_some_and(|session| workbench.receives(session, it.to)));
        let sent = own.find(|it| it.id == message || it.kind == Kind::Post(message));
        let sent = sent.ok_or_else(|| {
            let id = message.0;
            format!(
                "You have got no message with the id {id}. The id stands in the tag around the \
                 message."
            )
        })?;
        let sender = self
            .reader(sent.from)
            .ok_or("Whoever sent it was deleted.")?;
        let latest = self.latest(sender, Some(sent.chain))?;
        let told = format!("`{}`:\n{latest}", self.name_of(sent.from));
        Ok((Act::Read(sent.from), told))
    }

    /// Gives an item to another bot, which is woken for it.
    pub fn hand_over(
        &mut self,
        sender: SessionId,
        space: Space,
        number: u32,
        to: &str,
        text: String,
    ) -> Told {
        let id = self.open_item_for(sender, number)?;
        let to = self.space_beside(space, to).ok_or_else(|| nobody(to))?;
        self.require_awake(Party::Bot(to))?;
        let workbench = self.ledger.workbench();
        if open_jobs(workbench, id) > 0 {
            return Err(format!(
                "Nothing was handed over: a worker on #{number} has not reported yet. Wait for \
                 its report, or stop it."
            ));
        }
        let item = workbench.item(id);
        if item.is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_))) {
            return Err(format!(
                "Nothing was handed over: #{number} waits for an answer of the user, which comes \
                 to you."
            ));
        }
        if item.is_some_and(|item| workbench.mission_with(item).is_some()) {
            return Err(format!(
                "Nothing was handed over: #{number} belongs to the mission that you lead."
            ));
        }
        let posted = self.post(sender, Party::Bot(to), Kind::Handoff, text, Some(id));
        let posted = posted.map_err(|refusal| format!("Nothing was handed over: {refusal}."))?;
        if let Some(item) = self.ledger.edit::<Item>(id) {
            let _ = item.hand_to(to);
        }
        let name = self.name_of(Party::Bot(to));
        let told = format!("#{number} belongs to `{name}` now.") + held(posted.admission);
        Ok((Act::Sent(posted.id), told))
    }

    /// Where another bot gets what is sent from this space: in the same project, whether it has
    /// worked there before or not.
    fn space_beside(&self, space: Space, name: &str) -> Option<Space> {
        let mut bots = self.ledger.workbench().bots.iter();
        let other = bots.find(|other| other.id != space.bot && is_same_name(&other.name, name));
        other.map(|other| space.of(other.id))
    }

    /// Whether someone who gets a message can do anything about it.
    fn require_awake(&self, to: Party) -> Result<(), String> {
        let workbench = self.ledger.workbench();
        match to {
            Party::Bot(_) | Party::Session(_)
                if workbench
                    .space_of(to)
                    .is_some_and(|space| workbench.is_paused(space)) =>
            {
                Err(format!(
                    "Nothing was sent: the user has paused `{}`, so it does nothing before they \
                     let it go on.",
                    self.name_of(to)
                ))
            }
            _ => Ok(()),
        }
    }
}

fn nobody(name: &str) -> String {
    format!("Nothing was sent: you know nobody called `{name}`. `overview` lists everyone.")
}

/// What the sender has to know if a message does not move.
pub fn held(admission: Admission) -> &'static str {
    match admission {
        Admission::Deliver => "",
        Admission::Paused(_) => {
            " For now it waits: this exchange has gone on for long, and Mia has asked the user \
             whether it may go on. End your turn."
        }
    }
}
