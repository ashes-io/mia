//! What bots and workers say to each other, and what of it is still open.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use jiff::Timestamp;

use crate::{
    BotId, Chain, ChainId, Delivery, Kind, Message, MessageId, Party, Portrait, Session, Space,
    Word, Workbench,
};

/// A chain as one conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Conversation<'a> {
    pub chain: &'a Chain,
    /// In the order in which it was said. There is always something.
    pub said: Vec<Said<'a>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Said<'a> {
    /// The user's own words, to one of those who take part.
    Word(&'a Word),
    Message(&'a Message),
}

impl Said<'_> {
    pub fn at(&self) -> Timestamp {
        match self {
            Self::Word(word) => word.at,
            Self::Message(message) => message.sent_at,
        }
    }
}

impl Workbench {
    /// Every chain, the one in which something was said last coming first.
    pub fn conversations(&self) -> Vec<Conversation<'_>> {
        let mut messages = HashMap::<ChainId, Vec<Said>>::new();
        for message in self.messages.iter() {
            let said = messages.entry(message.chain).or_default();
            said.push(Said::Message(message));
        }
        let chains = self.chains.iter().filter_map(|chain| {
            let mut said: Vec<_> = chain.words.iter().map(Said::Word).collect();
            said.extend(messages.remove(&chain.id).unwrap_or_default());
            said.sort_by_key(Said::at);
            (!said.is_empty()).then_some(Conversation { chain, said })
        });
        let mut conversations: Vec<_> = chains.collect();
        conversations.sort_by_key(|it| Reverse(it.said.last().map(Said::at)));
        conversations
    }

    /// The questions that somebody still waits to have answered, the oldest first. The report of
    /// a worker answers all that it was asked before.
    pub fn open_questions(&self) -> Vec<&Message> {
        let stopped = self.chains.iter().filter(|chain| chain.is_stopped());
        let stopped: HashSet<_> = stopped.map(|chain| chain.id).collect();
        let mut answered = HashSet::<MessageId>::new();
        let mut reported = HashSet::<Party>::new();
        let mut open = Vec::new();
        // Whatever answers a question comes after it.
        for message in self.messages.iter().rev() {
            match message.kind {
                Kind::Reply { to, .. } => drop(answered.insert(to)),
                Kind::Report(_) => drop(reported.insert(message.from)),
                Kind::Question
                    if message.delivery != Delivery::Canceled
                        && !answered.contains(&message.id)
                        && !reported.contains(&message.to)
                        && !stopped.contains(&message.chain)
                        && self.listens(message.from) =>
                {
                    open.push(message);
                }
                _ => {}
            }
        }
        open.reverse();
        open
    }

    /// Whether anybody works on what was said in a chain, has not read all of it yet, or waits for
    /// an answer.
    pub fn goes_on(&self, chain: ChainId) -> bool {
        let mut messages = self.messages.iter().filter(|it| it.chain == chain);
        let is_read =
            |it: &Message| matches!(it.delivery, Delivery::Delivered | Delivery::Canceled);
        let works = |it: &Session| it.state.is_running() || it.has_open_job();
        let caused = |it: &Session| it.cause.is_some_and(|cause| cause.chain == chain);
        messages.any(|it| !is_read(it))
            || self.open_questions().iter().any(|it| it.chain == chain)
            || self.sessions.iter().any(|it| caused(it) && works(it))
    }

    /// Whether an answer still matters to somebody: a bot in a space that exists, a non-archived
    /// bot conversation session, or a worker whose job is not over.
    pub fn listens(&self, party: Party) -> bool {
        match party {
            Party::Bot(space) => self.has_space(space),
            Party::Session(session) => self.session(session).is_some_and(|it| {
                !it.archived
                    && matches!(it.role, crate::Role::Home(_) | crate::Role::Run { .. })
                    && it.bot().is_some_and(|bot| self.bot(bot).is_some())
            }),
            Party::Worker(worker) => self.session(worker).is_some_and(|it| it.has_open_job()),
        }
    }

    /// The space of a bot, if it still has that, or the one that a session or worker works for.
    pub fn space_of(&self, party: Party) -> Option<Space> {
        match party {
            Party::Bot(space) => self.has_space(space).then_some(space),
            Party::Session(session) | Party::Worker(session) => self.session(session)?.space(),
        }
    }

    /// The bot itself, or the one that a session or worker works for.
    pub fn bot_of(&self, party: Party) -> Option<BotId> {
        match party {
            Party::Bot(space) => self.bot(space.bot).map(|bot| bot.id),
            Party::Session(session) | Party::Worker(session) => self.session(session)?.bot(),
        }
    }

    /// The portrait of a bot, of a member, or of any other worker, which has that of its bot unless
    /// it has one of its own.
    pub fn portrait_of(&self, party: Party) -> Option<Portrait> {
        if let Party::Worker(worker) = party {
            let member = self.mission_of(worker).and_then(|it| it.member(worker));
            let own = member.map(|member| member.portrait);
            if let Some(own) = own.or_else(|| self.session(worker)?.portrait) {
                return Some(own);
            }
        }
        let bot = self.bot_of(party)?;
        Some(self.bot(bot)?.portrait)
    }

    /// The bots that take part in a chain, by themselves or through their workers, the one that
    /// began first.
    pub fn bots_in(&self, chain: ChainId) -> Vec<BotId> {
        let messages = self.messages.iter().filter(|it| it.chain == chain);
        let mut bots = Vec::new();
        for party in messages.flat_map(|message| [message.from, message.to]) {
            if let Some(bot) = self.bot_of(party)
                && !bots.contains(&bot)
            {
                bots.push(bot);
            }
        }
        bots
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{AgentChoice, AgentId, Bot, PermissionMode, Portrait, Role, Session, Verdict};

    const ADA: u128 = 1;
    const GRACE: u128 = 2;
    const WORKER: u128 = 3;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(60 * minute).unwrap()
    }

    fn agent() -> AgentChoice {
        AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        }
    }

    fn bot(n: u128) -> Bot {
        Bot {
            id: id(n),
            name: n.to_string(),
            position: String::new(),
            job: String::new(),
            portrait: Portrait::for_new_bot(None, &[]),
            agent: agent(),
            mode: None,
            permission: PermissionMode::Ask,
            paused: false,
            paused_in: Default::default(),
            browser: true,
            template: None,
        }
    }

    /// Ada with a worker, and Grace.
    fn workbench(messages: Vec<Message>) -> Workbench {
        let role = Role::Worker {
            space: space(ADA),
            item: None,
            parent: None,
        };
        Workbench {
            bots: vec![bot(ADA), bot(GRACE)],
            sessions: vec![Session::new(id(WORKER), role, agent(), at(0))],
            chains: vec![Chain::new(id(1)), Chain::new(id(2))].into(),
            messages: messages.into(),
            ..Default::default()
        }
    }

    fn space(bot: u128) -> Space {
        Space::without_project(id(bot))
    }

    fn ada() -> Party {
        Party::Bot(space(ADA))
    }

    fn grace() -> Party {
        Party::Bot(space(GRACE))
    }

    fn worker() -> Party {
        Party::Worker(id(WORKER))
    }

    /// Sent at the minute that is also its id.
    fn message(n: u64, chain: u128, from: Party, to: Party, kind: Kind) -> Message {
        Message {
            id: MessageId(n),
            chain: id(chain),
            hop: 0,
            from,
            to,
            kind,
            text: n.to_string(),
            item: None,
            sent_at: at(n as i64),
            delivery: Delivery::Delivered,
        }
    }

    fn reply(to: u64) -> Kind {
        Kind::Reply {
            to: MessageId(to),
            automatic: false,
        }
    }

    fn open(workbench: &Workbench) -> Vec<u64> {
        let questions = workbench.open_questions();
        questions.iter().map(|question| question.id.0).collect()
    }

    #[test]
    fn a_question_is_open_until_it_is_answered() {
        let ask = |n| message(n, 1, ada(), grace(), Kind::Question);
        let mut canceled = ask(3);
        canceled.delivery = Delivery::Canceled;
        let note = message(4, 1, ada(), grace(), Kind::Note);
        let answer = message(5, 1, grace(), ada(), reply(2));
        let workbench = workbench(vec![ask(1), ask(2), canceled, note, answer, ask(6)]);
        assert_eq!(open(&workbench), [1, 6]);
    }

    #[test]
    fn a_report_answers_what_the_worker_was_asked_before() {
        let ask = |n| message(n, 1, ada(), worker(), Kind::Question);
        let report = Kind::Report(Verdict::Succeeded);
        let report = message(2, 1, worker(), ada(), report);
        assert_eq!(open(&workbench(vec![ask(1), report, ask(3)])), [3]);
    }

    #[test]
    fn nobody_waits_for_an_answer_who_is_gone_or_done_or_was_stopped() {
        let asked = vec![
            message(1, 1, worker(), ada(), Kind::Question),
            message(2, 2, grace(), ada(), Kind::Question),
        ];
        let known = workbench(asked);
        assert_eq!(open(&known), [1, 2]);

        let mut done = known.clone();
        done.sessions[0].verdict = Some(Verdict::Failed);
        assert_eq!(open(&done), [2]);

        let mut deleted = known.clone();
        deleted.bots.pop();
        assert_eq!(open(&deleted), [1]);

        let elsewhere = Space {
            project: Some(id(9)),
            ..space(ADA)
        };
        let mut moved = known.clone();
        moved.messages = vec![message(
            3,
            1,
            Party::Bot(elsewhere),
            grace(),
            Kind::Question,
        )]
        .into();
        assert!(open(&moved).is_empty(), "she has no such space");
        let home = Session::new(id(4), Role::Home(elsewhere), agent(), at(0));
        moved.sessions.push(home);
        assert_eq!(open(&moved), [3]);

        let mut stopped = known;
        stopped.chains.edit(|it| it.id == id(1)).unwrap().stop();
        assert_eq!(open(&stopped), [2]);
    }

    #[test]
    fn a_chain_goes_on_until_all_is_read_answered_and_done() {
        let job = message(1, 1, ada(), worker(), Kind::Job);
        let report = Kind::Report(Verdict::Succeeded);
        let report = message(2, 1, worker(), ada(), report);
        let mut over = workbench(vec![job, report]);
        over.sessions[0].cause = Some(Chain::new(id(1)).cause());
        over.sessions[0].verdict = Some(Verdict::Succeeded);
        assert!(!over.goes_on(id(1)));

        let mut at_work = over.clone();
        at_work.sessions[0].verdict = None;
        assert!(at_work.goes_on(id(1)) && !at_work.goes_on(id(2)));

        let mut unread = over.clone();
        let mut note = message(3, 1, ada(), grace(), Kind::Note);
        note.delivery = Delivery::Waiting;
        unread.messages.push(note);
        assert!(unread.goes_on(id(1)));

        let mut asked = over;
        let question = message(3, 1, ada(), grace(), Kind::Question);
        asked.messages.push(question);
        assert!(asked.goes_on(id(1)));
    }

    #[test]
    fn a_conversation_holds_words_and_messages_in_the_order_they_were_said() {
        let mut workbench = workbench(vec![
            message(2, 1, ada(), grace(), Kind::Question),
            message(3, 2, worker(), ada(), Kind::Note),
            message(5, 1, grace(), ada(), reply(2)),
        ]);
        let word = |minute, text: &str| Word {
            to: ada(),
            words: text.into(),
            at: at(minute),
        };
        let chain = workbench.chains.edit(|it| it.id == id(1)).unwrap();
        chain.user_spoke(word(1, "Ask Grace"));
        chain.user_spoke(word(4, "Hurry"));

        let conversations = workbench.conversations();
        let said: Vec<_> = conversations
            .iter()
            .map(|conversation| {
                let texts = conversation.said.iter().map(|said| match said {
                    Said::Word(word) => word.words.text.clone(),
                    Said::Message(message) => message.text.clone(),
                });
                texts.collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(said, [vec!["Ask Grace", "2", "Hurry", "5"], vec!["3"]]);
        assert_eq!(workbench.bots_in(id(1)), [id(ADA), id(GRACE)]);
        assert_eq!(workbench.bots_in(id(2)), [id(ADA)]);
    }

    #[test]
    fn a_member_has_its_own_portrait_and_another_worker_its_own_or_that_of_its_bot() {
        use crate::{
            Appointment, CommitId, Duty, Formation, Member, Mission, MissionLimits, Terms, Worktree,
        };

        let mut workbench = workbench(Vec::new());
        let bot_portrait = workbench.bots[0].portrait;
        let member_portrait = Portrait::for_new_bot(None, &[bot_portrait]);
        assert_ne!(bot_portrait, member_portrait);
        assert_eq!(workbench.portrait_of(ada()), Some(bot_portrait));
        assert_eq!(workbench.portrait_of(worker()), Some(bot_portrait));
        let Party::Worker(engineer) = worker() else {
            unreachable!()
        };
        let engineer = workbench.sessions.iter_mut().find(|it| it.id == engineer);
        engineer.unwrap().portrait = Some(member_portrait);
        assert_eq!(workbench.portrait_of(worker()), Some(member_portrait));

        let member_id = id(9);
        let role = Role::Worker {
            space: Space::without_project(id(ADA)),
            item: None,
            parent: None,
        };
        let agent = workbench.bots[0].agent.clone();
        workbench
            .sessions
            .push(Session::new(member_id, role, agent, at(0)));
        let terms = Terms {
            goal: id(1),
            formation: Formation::Swarm,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let worktree = Worktree {
            repository: "/work/.git".into(),
            path: "/data/m".into(),
            folder: "/data/m".into(),
            branch: "mia/m".into(),
            start: CommitId("01".into()),
            target: None,
            left_out: 0,
        };
        let mut mission = Mission::new(
            id(1),
            Space::without_project(id(ADA)),
            id(90),
            terms,
            worktree,
            at(0),
        );
        mission.members.push(Member {
            session: member_id,
            duty: Duty::Build,
            portrait: member_portrait,
            takes_over: None,
            appointment: Appointment::default(),
        });
        workbench.missions.push(mission);
        assert_eq!(
            workbench.portrait_of(Party::Worker(member_id)),
            Some(member_portrait)
        );
    }
}
