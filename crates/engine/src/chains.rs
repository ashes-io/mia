//! What the user does about the conversations among bots and workers, and what mia says in them
//! for those who cannot answer.

use std::collections::HashSet;

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use mia_domain::{
    BotId, Cause, Chain, ChainCommand, ChainId, Delivery, Item, ItemState, Kind, Limit, Limits,
    Message, MessageCommand, MessageId, NoReport, Outcome, Party, Refused, Session, SessionId,
    SessionState, Space, Spent, Word, Words,
};

use crate::{
    core::{Core, new_id},
    sessions::is_in_turn,
};

impl Core {
    pub fn chain_command(&mut self, command: ChainCommand) -> Result<(), Refused> {
        self.stirred = true;
        match command {
            ChainCommand::Continue(chain) => self.let_go_on(chain, None),
            ChainCommand::Stop(chain) => self.stop_chain(chain),
            ChainCommand::Say { chain, to, words } => {
                if words.is_empty() {
                    return Err(Refused::Empty);
                }
                self.chain(chain).ok_or(Refused::Gone)?;
                let target = self.reader(to);
                let same =
                    |party: Party| party == to || target.is_some() && self.reader(party) == target;
                let takes_part = |it: &Message| it.chain == chain && (same(it.from) || same(it.to));
                let messages = &self.ledger.workbench().messages;
                if !messages.iter().any(takes_part) {
                    return Err(Refused::Gone);
                }
                let session = match to {
                    Party::Bot(space) => self.home(space)?,
                    Party::Session(session) | Party::Worker(session) => self.known(session)?.id,
                };
                self.require_active_bot(session)?;
                self.add_prompt(session, words.clone(), Some(chain))?;
                let at = self.now();
                self.let_go_on(chain, Some(Word { to, words, at }))
            }
        }
    }

    pub fn message_command(&mut self, command: MessageCommand) -> Result<(), Refused> {
        let (MessageCommand::SendAgain(ids) | MessageCommand::TakeBack(ids)) = &command;
        let workbench = self.ledger.workbench();
        let messages: Vec<_> = ids.iter().filter_map(|id| workbench.message(*id)).collect();
        if messages.is_empty() {
            return Err(Refused::Gone);
        }
        let open = messages.into_iter().filter(|it| it.delivery.is_open());
        let open: Vec<_> = open.cloned().collect();
        if open.is_empty() {
            return Err(Refused::Delivered);
        }
        self.stirred = true;
        for message in open {
            match command {
                MessageCommand::SendAgain(_) => {
                    self.advance(&[message.id], Delivery::Waiting);
                    if let Some(receiver) = self.reader(message.to) {
                        self.try_again(receiver);
                    }
                }
                MessageCommand::TakeBack(_) => self.take_back(&message),
            }
        }
        Ok(())
    }

    /// The user does not want a message to be read. Nobody waits in vain because of that.
    fn take_back(&mut self, message: &Message) {
        match (message.kind, message.to) {
            (Kind::Question, _) => {
                self.answer_for(
                    message,
                    "the user took the question back before it was read",
                );
            }
            (Kind::Job, Party::Worker(worker)) => {
                let why = "The user took the job back before it began.";
                self.give_up(worker, NoReport::StoppedByUser, why);
                self.end_program(worker, false);
            }
            _ => self.withdraw(message),
        }
    }

    /// Makes sure that nobody gets a message any more. An item that it was to hand over stays
    /// where it was.
    fn withdraw(&mut self, message: &Message) {
        self.advance(&[message.id], Delivery::Canceled);
        if message.kind == Kind::Handoff
            && let Some(item) = message.item
            && let Some(from) = self.ledger.workbench().space_of(message.from)
            && let Some(item) = self.ledger.edit::<Item>(item)
            && Party::Bot(item.owner) == message.to
        {
            let _ = item.hand_to(from);
            if let Party::Session(origin) = message.from {
                item.session = Some(origin);
            }
        }
    }

    /// Everything that a bot has not read in this space goes back to where it came from.
    pub fn withdraw_mail_to(&mut self, space: Space) {
        let sessions: HashSet<_> = self
            .ledger
            .workbench()
            .sessions
            .iter()
            .filter(|session| session.space() == Some(space))
            .map(|session| session.id)
            .collect();
        let open = self.open_mail(|message| match message.to {
            Party::Bot(target) => target == space,
            Party::Session(id) | Party::Worker(id) => sessions.contains(&id),
        });
        for message in open {
            self.withdraw(&message);
        }
    }

    fn open_mail(&self, which: impl Fn(&Message) -> bool) -> Vec<Message> {
        let messages = self.ledger.workbench().messages.iter();
        let open = messages.filter(|message| message.delivery.is_open() && which(message));
        open.cloned().collect()
    }

    /// Lets a chain go on, whatever has kept it from that.
    fn let_go_on(&mut self, id: ChainId, word: Option<Word>) -> Result<(), Refused> {
        let chain = self.chain(id).ok_or(Refused::Gone)?;
        if chain.paused() == Some(Limit::Tokens) {
            let bots = self.ledger.workbench().bots_in(id).into_iter();
            let sessions: Vec<_> = bots.flat_map(|bot| self.sessions_of_bot(bot)).collect();
            for session in sessions {
                self.existing(session)?.spent = Spent::default();
            }
        }
        let chain = self.ledger.edit::<Chain>(id).ok_or(Refused::Gone)?;
        match word {
            Some(word) => chain.user_spoke(word),
            None => chain.go_on(),
        }
        self.stirred = true;
        Ok(())
    }

    fn stop_chain(&mut self, id: ChainId) -> Result<(), Refused> {
        self.chain(id).ok_or(Refused::Gone)?;
        let workbench = self.ledger.workbench();
        // Whoever has a job from this chain, or is about to read something in it.
        let involved = workbench.messages.iter().filter(|message| {
            message.chain == id
                && (message.kind == Kind::Job || message.delivery == Delivery::HandedOver)
        });
        let involved: HashSet<_> = involved
            .filter_map(|message| self.reader(message.to))
            .collect();
        let sessions = workbench.sessions.iter().filter(|session| {
            session.cause.is_some_and(|cause| cause.chain == id) && is_in_turn(&session.state)
                || involved.contains(&session.id)
        });
        let sessions: Vec<_> = sessions.map(|it| (it.id, it.has_open_job())).collect();
        for (session, has_open_job) in sessions {
            if has_open_job {
                self.give_up(session, NoReport::StoppedByUser, "The user stopped it.");
                self.end_program(session, false);
            } else if self.is_in_turn_soon(session) {
                self.interrupt(session)?;
            }
        }
        for message in self.open_mail(|message| message.chain == id) {
            self.withdraw(&message);
        }
        if let Some(chain) = self.ledger.edit::<Chain>(id) {
            chain.stop();
        }
        Ok(())
    }

    /// The agent has begun with something the user has said, whose words are not known if they
    /// were typed on a terminal. That begins a new chain, unless it was said in one, or the one
    /// that the session is in waits for a word from the user.
    pub fn user_spoke(&mut self, id: SessionId, said_in: Option<ChainId>, words: Option<Words>) {
        let Ok(session) = self.known(id) else {
            return;
        };
        let Some(to) = session.speaks_for() else {
            return;
        };
        let own = session.cause.and_then(|cause| self.chain(cause.chain));
        let paused = own.filter(|chain| chain.paused().is_some());
        let at = self.now();
        let word = words.map(|words| Word { to, words, at });
        let (chain, word) = match (said_in, paused.map(|chain| chain.id)) {
            // It is noted there already.
            (Some(chain), _) => (Some(chain), None),
            (None, Some(chain)) => {
                let _ = self.let_go_on(chain, word);
                (Some(chain), None)
            }
            (None, None) => (None, word),
        };
        let cause = chain.and_then(|id| self.chain(id)).map(Chain::cause);
        if let Ok(session) = self.existing(id) {
            session.cause = Some(cause.unwrap_or_else(|| Cause::new(new_id())));
        }
        if let Some(program) = self.programs.get_mut(&id) {
            program.word = word;
        }
        self.user_spoke_to_lead(id);
    }

    /// Answers in place of everyone who cannot, and withdraws what nobody waits for any more.
    pub fn mind_the_mail(&mut self) {
        let open = self.ledger.workbench().open_questions();
        let unanswered = open.into_iter();
        let unanswered = unanswered.filter_map(|it| Some((it.clone(), self.why_no_answer(it)?)));
        for (question, why) in unanswered.collect::<Vec<_>>() {
            self.answer_for(&question, &why);
        }

        let workbench = self.ledger.workbench();
        let open = workbench.open_questions();
        let limits: Limits = self.setting(Limits::NAME);
        let ends = limits.reply_within.into_iter().flat_map(|within| {
            open.iter()
                .filter_map(move |it| it.sent_at.checked_add(within).ok())
        });
        let answers_due = ends.min();
        let open: HashSet<_> = open.iter().map(|question| question.id).collect();
        let pointless = self.open_mail(|message| match message.kind {
            Kind::Question => !open.contains(&message.id),
            _ => !workbench.listens(message.to),
        });
        for message in pointless {
            self.withdraw(&message);
        }
        self.answers_due = answers_due;
    }

    fn answer_for(&mut self, question: &Message, why: &str) {
        let kind = Kind::Reply {
            to: question.id,
            automatic: true,
        };
        let text = format!(
            "There is no answer: {why}.\n\nMia says this in place of whoever you asked. If an \
             answer comes after all, it will be another message."
        );
        let cause = Cause {
            chain: question.chain,
            hop: question.hop + 1,
        };
        let (from, to) = (question.to, question.from);
        let _ = self.store(from, to, kind, text, question.item, cause);
    }

    /// Why a question will not be answered, for the one who asked. `None` if it still can be.
    fn why_no_answer(&self, question: &Message) -> Option<String> {
        let now = self.now();
        let workbench = self.ledger.workbench();
        let Some(space) = workbench.space_of(question.to) else {
            return Some("the user has deleted whoever you asked".into());
        };
        if matches!(question.to, Party::Session(_)) && !workbench.listens(question.to) {
            return Some("the user has archived whoever you asked".into());
        }
        // Within one space, everything goes on together when it does.
        if workbench.is_paused(space) && workbench.space_of(question.from) != Some(space) {
            return Some(format!(
                "the user has paused {}",
                self.name_of(Party::Bot(space))
            ));
        }
        let limits: Limits = self.setting(Limits::NAME);
        if let Some(limit) = limits.reply_within
            && now.duration_since(question.sent_at) >= limit
        {
            return Some(format!("none has come within {limit:#}"));
        }
        let session = self.reader(question.to)?;
        let session = workbench.session(session)?;
        let has_read = question.delivery == Delivery::Delivered;
        match &session.state {
            SessionState::CannotStart(obstacle) => {
                Some(format!("the agent cannot start: {obstacle}"))
            }
            SessionState::Idle(Some(Outcome::Failed { reason, .. }))
                if has_read && session.state.needs_user(now) =>
            {
                Some(format!("the agent's turn has failed: {reason}"))
            }
            // A worker goes on with its job, and then with the question.
            SessionState::Idle(Some(Outcome::Interrupted))
            | SessionState::Stopped { interrupted: true }
                if has_read && !session.has_open_job() =>
            {
                Some("the agent was stopped in the middle of its turn".into())
            }
            _ => None,
        }
    }

    /// The first of the questions its agent has read that a session still has to answer, unless
    /// the answer may depend on something that is to come.
    pub fn forgotten_question(&self, session: &Session, read: &[MessageId]) -> Option<MessageId> {
        if read.is_empty() {
            return None;
        }
        let open = self.ledger.workbench().open_questions();
        let mut open = open.iter().filter(|it| read.contains(&it.id));
        let forgotten = open.find(|it| !self.awaits_something(session, it.sent_at));
        forgotten.map(|question| question.id)
    }

    /// Whether something is still to come that a session has asked for since then: an answer of
    /// the user or of somebody else, or the report on a job.
    pub fn awaits_something(&self, session: &Session, since: Timestamp) -> bool {
        let workbench = self.ledger.workbench();
        let asks_the_user = |item: &Item| {
            item.asker == Some(session.id)
                && item.since() >= since
                && matches!(item.state(), ItemState::NeedsYou(_))
        };
        let is_own = |message: &Message| {
            workbench.receives(session, message.from) && message.sent_at >= since
        };
        // A worker whose job is over does not listen any more.
        let is_open_job = |it: &Message| it.kind == Kind::Job && workbench.listens(it.to);
        let pages = &session.page_requests;
        !pages.news().is_empty()
            || pages.open().iter().any(|request| request.since >= since)
            || workbench.items.iter().any(asks_the_user)
            || workbench.open_questions().into_iter().any(is_own)
            || workbench
                .messages
                .iter()
                .any(|it| is_own(it) && is_open_job(it))
            || self.awaits_board(session, since)
    }

    /// The session in which messages to a bot, session, or worker arrive.
    pub fn reader(&self, party: Party) -> Option<SessionId> {
        self.ledger
            .workbench()
            .session_for_party(party)
            .map(|session| session.id)
    }

    /// What all agents of a bot have used today.
    pub fn tokens_today(&self, bot: BotId) -> u64 {
        let today = self.today();
        let sessions = self.ledger.workbench().sessions.iter();
        let sessions = sessions.filter(|session| session.bot() == Some(bot));
        sessions.map(|session| session.spent.on(today)).sum()
    }

    pub fn today(&self) -> Date {
        self.now().to_zoned_datetime(TimeZone::system()).date()
    }
}
