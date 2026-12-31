use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    Delivery, Duty, ItemId, Kind, Leads, Limits, Message, MessageId, Mission, MissionId, Party,
    Refusal, TalksWith, Words, Workbench,
    message::{attribute, wrap},
};

/// Something that somebody says to everybody in a mission. Those whom it wakes get it as a
/// [`Message`] as well. The others find it on the board when they next read there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Post {
    /// Counted together with the messages, so that all that is said in a mission has one order.
    pub id: MessageId,
    pub mission: MissionId,
    pub from: Speaker,
    pub words: Words,
    pub wakes: Vec<Party>,
    pub item: Option<ItemId>,
    /// The one that this is an answer to.
    pub answers: Option<MessageId>,
    pub at: Timestamp,
    /// How many posts have led to this one, each by waking whoever wrote the next.
    pub hop: u32,
}

/// Whoever says something on a board. Only what the user says is the word of the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Speaker {
    User,
    Party(Party),
}

/// What somebody is about to say on the board of a mission.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPost {
    pub from: Speaker,
    pub words: Words,
    pub names: Vec<Named>,
    pub item: Option<ItemId>,
    pub answers: Option<MessageId>,
}

/// Whom a post is to wake.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Named {
    Everybody,
    Duty(Duty),
    One(Party),
}

/// Why a post does not wake somebody whom it names. They can read it all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hush {
    /// The same one has woken them too often in a short time.
    TooOften,
    /// Too many posts in a row have come of each other, and nothing else.
    TooFar,
}

/// Why a post does not come to stand on the board.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotPosted {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("nobody whom it names is there any more")]
    NobodyThere(Named),
    #[error("there is no {} on the board", .0.0)]
    NoSuchPost(MessageId),
}

/// All that is said in a mission: what stands there for everybody, and the jobs, reports and other
/// messages between the members and whoever leads.
#[derive(Clone, Copy, Debug)]
pub struct Board<'a> {
    workbench: &'a Workbench,
    mission: &'a Mission,
}

/// One thing that was said in a mission.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OnBoard<'a> {
    Post(&'a Post),
    Message(&'a Message),
}

impl OnBoard<'_> {
    pub fn id(&self) -> MessageId {
        match self {
            Self::Post(post) => post.id,
            Self::Message(message) => message.id,
        }
    }

    pub fn from(&self) -> Speaker {
        match self {
            Self::Post(post) => post.from,
            Self::Message(message) => Speaker::Party(message.from),
        }
    }

    pub fn item(&self) -> Option<ItemId> {
        match self {
            Self::Post(post) => post.item,
            Self::Message(message) => message.item,
        }
    }

    /// The text as an agent gets it that reads the board, in a tag as with
    /// [`Message::envelope`]. Only what the user says is marked as theirs.
    pub fn envelope(
        &self,
        name_of: impl Fn(Party) -> String,
        item: Option<u32>,
        nonce: &str,
    ) -> String {
        let post = match self {
            Self::Message(message) => {
                let (from, to) = (name_of(message.from), name_of(message.to));
                return message.envelope_on_board(&from, &to, item, nonce);
            }
            Self::Post(post) => post,
        };
        let mut about = match post.from {
            Speaker::User => "user=\"true\"".into(),
            Speaker::Party(party) => format!("from=\"{}\"", attribute(&name_of(party))),
        };
        if !post.wakes.is_empty() {
            let wakes: Vec<_> = post.wakes.iter().map(|party| name_of(*party)).collect();
            about += &format!(" for=\"{}\"", attribute(&wakes.join(", ")));
        }
        about += " kind=\"post\"";
        if let Some(answers) = post.answers {
            about += &format!(" answers=\"{}\"", answers.0);
        }
        wrap(post.id, &about, item, &post.words.text, nonce)
    }

    /// Whether somebody knows it without reading the board, because they have said it or get it.
    fn is_known_to(&self, party: Party) -> bool {
        match self {
            Self::Post(post) => post.from == Speaker::Party(party) || post.wakes.contains(&party),
            Self::Message(message) => [message.from, message.to].contains(&party),
        }
    }
}

impl Mission {
    /// Whether somebody reads and writes on the board.
    pub fn is_at_board(&self, party: Party) -> bool {
        let talks_with = self.terms.formation.arrangement().talks_with;
        talks_with == TalksWith::Everybody && self.takes_part(party)
    }

    fn takes_part(&self, party: Party) -> bool {
        party == self.owner_party()
            || matches!(party, Party::Worker(session) if self.member(session).is_some())
    }

    fn has_duty(&self, party: Party, duty: &Duty) -> bool {
        if party == self.owner_party() {
            return self.terms.formation.arrangement().lead == Leads::Bot && *duty == Duty::Lead;
        }
        match party {
            Party::Worker(session) => self.member(session).is_some_and(|it| it.duty == *duty),
            Party::Bot(_) | Party::Session(_) => false,
        }
    }

    /// Whoever goes on with the work of a member, or else the member itself. Addressing the
    /// mission's space by `Party::Bot` resolves to this mission's owning session party.
    fn successor(&self, party: Party) -> Party {
        if party == Party::Bot(self.space) {
            return self.owner_party();
        }
        let next = |party| {
            let mut members = self.members.iter();
            let next = members.find(|it| it.takes_over.map(Party::Worker) == Some(party));
            next.map(|it| Party::Worker(it.session))
        };
        std::iter::successors(Some(party), |party| next(*party))
            .last()
            .unwrap_or(party)
    }
}

impl Workbench {
    pub fn board(&self, mission: MissionId) -> Option<Board<'_>> {
        let mission = self.mission(mission)?;
        let workbench = self;
        Some(Board { workbench, mission })
    }

    pub fn post(&self, id: MessageId) -> Option<&Post> {
        self.posts.at_key(&id, |post| post.id)
    }
}

impl<'a> Board<'a> {
    pub fn mission(&self) -> &'a Mission {
        self.mission
    }

    /// All who hear what is said to them: whoever leads, and the members whose job is not over.
    pub fn there(&self) -> Vec<Party> {
        let members = self.mission.members.iter();
        let members = members.map(|member| Party::Worker(member.session));
        let all = [self.mission.owner_party()].into_iter().chain(members);
        all.filter(|party| self.workbench.listens(*party)).collect()
    }

    /// The first one first.
    pub fn all(&self) -> Vec<OnBoard<'a>> {
        let is_member = |party| matches!(party, Party::Worker(_)) && self.mission.takes_part(party);
        let messages = self.workbench.messages.iter().filter(|message| {
            // One that carries a post says nothing new.
            !matches!(message.kind, Kind::Post(_))
                && (is_member(message.from) || is_member(message.to))
        });
        let posts = self.posts().map(OnBoard::Post);
        let mut all: Vec<_> = posts.chain(messages.map(OnBoard::Message)).collect();
        all.sort_by_key(OnBoard::id);
        all
    }

    /// What somebody has not read yet, without what they have said or get by itself.
    pub fn unread(&self, reader: Party) -> Vec<OnBoard<'a>> {
        let read_up_to = self.mission.read_up_to(reader);
        let mut unread = self.all();
        unread.retain(|it| Some(it.id()) > read_up_to && !it.is_known_to(reader));
        unread
    }

    /// Makes a post of what somebody wants to say, and tells who is named in it but not woken.
    /// Whatever the user says is said.
    pub fn admit(
        &self,
        id: MessageId,
        new: NewPost,
        limits: &Limits,
        now: Timestamp,
    ) -> Result<(Post, Vec<(Party, Hush)>), NotPosted> {
        if let Some(answers) = new.answers
            && !self.all().iter().any(|it| it.id() == answers)
        {
            return Err(NotPosted::NoSuchPost(answers));
        }
        let mut hop = 0;
        let mut wakes = self.named(new.from, &new.names)?;
        let mut hushed = Vec::new();
        if let Speaker::Party(from) = new.from {
            self.check(from, &new.words.text, limits, now)?;
            hop = self.hop(from);
            wakes.retain(|to| {
                let hush = match limits.hops.is_some_and(|limit| hop > limit) {
                    true => Some(Hush::TooFar),
                    false => (self.often(new.from, *to, limits, now)).then_some(Hush::TooOften),
                };
                hushed.extend(hush.map(|hush| (*to, hush)));
                hush.is_none()
            });
        }
        let post = Post {
            id,
            mission: self.mission.id,
            from: new.from,
            words: new.words,
            wakes,
            item: new.item,
            answers: new.answers,
            at: now,
            hop,
        };
        Ok((post, hushed))
    }

    fn posts(&self) -> impl Iterator<Item = &'a Post> {
        let mission = self.mission.id;
        let posts = self.workbench.posts.iter();
        posts.filter(move |post| post.mission == mission)
    }

    /// How many posts have led to what somebody says now.
    fn hop(&self, from: Party) -> u32 {
        let session = self.workbench.session_for_party(from);
        let cause = session.and_then(|session| session.cause);
        let has_woken = |message: &&Message| {
            session.is_some_and(|session| self.workbench.receives(session, message.to))
                && message.kind.wakes()
                && message.delivery == Delivery::Delivered
                && Some(message.cause()) == cause
        };
        let call = self.workbench.messages.iter().rfind(has_woken);
        let post = call.and_then(|message| match message.kind {
            Kind::Post(post) => self.workbench.post(post),
            _ => None,
        });
        post.map_or(0, |post| post.hop + 1)
    }

    fn check(
        &self,
        from: Party,
        text: &str,
        limits: &Limits,
        now: Timestamp,
    ) -> Result<(), Refusal> {
        if !self.mission.is_at_board(from) {
            return Err(Refusal::NotAllowed);
        }
        if text.len() > limits.text_bytes {
            return Err(Refusal::TooLong(limits.text_bytes));
        }
        let is_repeated = |post: &Post| {
            post.from == Speaker::Party(from)
                && post.words.text == text
                && now.duration_since(post.at) < limits.repeat_window
        };
        match self.posts().any(is_repeated) {
            true => Err(Refusal::Repeated),
            false => Ok(()),
        }
    }

    /// Whether somebody has been woken by the same one as often as that may be.
    fn often(&self, from: Speaker, to: Party, limits: &Limits, now: Timestamp) -> bool {
        let Some(limit) = limits.per_pair else {
            return false;
        };
        let woken = self.posts().filter(|post| {
            post.from == from
                && post.wakes.contains(&to)
                && now.duration_since(post.at) < limits.pair_window
        });
        woken.count() >= limit
    }

    /// Everybody who is meant, once. Whoever has taken over from a member hears what is said to
    /// that one.
    fn named(&self, from: Speaker, names: &[Named]) -> Result<Vec<Party>, NotPosted> {
        let mut there = self.there();
        there.retain(|party| Speaker::Party(*party) != from);
        let is_meant = |party: Party, name: &Named| match name {
            Named::Everybody => true,
            Named::Duty(duty) => self.mission.has_duty(party, duty),
            Named::One(one) => self.mission.successor(*one) == party,
        };
        let is_there = |name: &&Named| there.iter().any(|party| is_meant(*party, name));
        let nobody = |name: &&Named| **name != Named::Everybody && !is_there(name);
        if let Some(name) = names.iter().find(nobody) {
            return Err(NotPosted::NobodyThere(name.clone()));
        }
        let mut wakes = there;
        wakes.retain(|party| names.iter().any(|name| is_meant(*party, name)));
        Ok(wakes)
    }
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan as _;
    use uuid::Uuid;

    use super::*;
    use crate::{
        AgentChoice, AgentId, Appointment, Bot, Cause, Formation, Member, MissionLimits,
        PermissionMode, Portrait, Role, Session, SessionId, Space, Terms, Verdict, Worktree,
    };

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::UNIX_EPOCH + second.seconds()
    }

    fn lead() -> Party {
        Party::Session(id(2))
    }

    fn member(n: u128) -> Party {
        Party::Worker(id(n))
    }

    fn agent() -> AgentChoice {
        AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        }
    }

    /// A mission that bot 1 leads, and what is said in it.
    struct Room {
        workbench: Workbench,
        limits: Limits,
        last: u64,
    }

    impl Room {
        /// The bot has session 2, and the members are named by their numbers.
        fn new(formation: Formation, members: &[(u128, Duty)]) -> Self {
            let bot = Bot {
                id: id(1),
                name: "Ada".into(),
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
            };
            let terms = Terms {
                goal: id(1),
                formation,
                limits: MissionLimits::default(),
                duties: Vec::new(),
                team: None,
                brief: None,
                script: None,
                args: Default::default(),
                permission: None,
            };
            let worktree = Worktree {
                repository: "/work/decoder/.git".into(),
                path: "/data/worktrees/decoder/faster-1".into(),
                folder: "/data/worktrees/decoder/faster-1".into(),
                branch: "mia/faster-1".into(),
                start: crate::CommitId("0199abc".into()),
                target: Some("main".into()),
                left_out: 0,
            };
            let space = Space::without_project(id(1));
            let home = Session::new(id(2), Role::Home(space), agent(), at(0));
            let mut room = Self {
                workbench: Workbench {
                    bots: vec![bot],
                    sessions: vec![home],
                    missions: vec![Mission::new(id(1), space, id(2), terms, worktree, at(0))],
                    ..Workbench::default()
                },
                limits: Limits::default(),
                last: 0,
            };
            for (n, duty) in members {
                room.joins(*n, duty.clone(), None);
            }
            room
        }

        /// Three builders and a reviewer.
        fn swarm() -> Self {
            let members = [
                (11, Duty::Build),
                (12, Duty::Build),
                (13, Duty::Build),
                (14, Duty::Review),
            ];
            Self::new(Formation::Swarm, &members)
        }

        fn joins(&mut self, n: u128, duty: Duty, takes_over: Option<u128>) {
            let space = Space::without_project(id(1));
            let role = Role::Worker {
                space,
                item: None,
                parent: Some(id(2)),
            };
            let session = Session::new(id(n), role, agent(), at(0));
            self.workbench.sessions.push(session);
            self.workbench.missions[0].members.push(Member {
                session: id(n),
                duty,
                portrait: Portrait::for_new_bot(None, &[]),
                takes_over: takes_over.map(id),
                appointment: Appointment::default(),
            });
        }

        fn session(&mut self, party: Party) -> Option<&mut Session> {
            let wanted: SessionId = match party {
                Party::Bot(_) => id(2),
                Party::Session(session) | Party::Worker(session) => session,
            };
            self.workbench
                .sessions
                .iter_mut()
                .find(|it| it.id == wanted)
        }

        fn ends_job(&mut self, n: u128) {
            self.session(member(n)).unwrap().verdict = Some(Verdict::Succeeded);
        }

        fn next(&mut self) -> MessageId {
            self.last += 1;
            MessageId(self.last)
        }

        /// Whoever gets it begins with it at once.
        fn sends(&mut self, from: Party, to: Party, kind: Kind) {
            let id = self.next();
            let message = Message {
                id,
                chain: self::id(1),
                hop: 0,
                from,
                to,
                kind,
                text: String::new(),
                item: None,
                sent_at: at(0),
                delivery: Delivery::Delivered,
            };
            if let Some(session) = self.session(to) {
                session.cause = Some(message.cause());
            }
            self.workbench.messages.push(message);
        }

        /// Says something and wakes whom it names, as far as it does.
        fn says(&mut self, new: NewPost, now: Timestamp) -> Result<Said, NotPosted> {
            let id = self.next();
            let board = self.workbench.board(self::id(1)).unwrap();
            let (post, hushed) = board.admit(id, new, &self.limits, now)?;
            let (from, wakes) = (post.from, post.wakes.clone());
            self.workbench.posts.push(post);
            let from = match from {
                Speaker::Party(from) => from,
                Speaker::User => lead(),
            };
            for to in &wakes {
                self.sends(from, *to, Kind::Post(id));
            }
            Ok(Said { id, wakes, hushed })
        }

        fn unread(&self, reader: Party) -> Vec<u64> {
            let board = self.workbench.board(id(1)).unwrap();
            board.unread(reader).iter().map(|it| it.id().0).collect()
        }
    }

    #[derive(Debug, PartialEq)]
    struct Said {
        id: MessageId,
        wakes: Vec<Party>,
        hushed: Vec<(Party, Hush)>,
    }

    fn post(from: Party, text: &str, names: &[Named]) -> NewPost {
        NewPost {
            from: Speaker::Party(from),
            words: text.into(),
            names: names.to_vec(),
            item: None,
            answers: None,
        }
    }

    #[test]
    fn a_post_wakes_those_whom_it_names_and_nobody_else() {
        let cases = [
            (vec![], vec![]),
            (vec![Named::One(member(12))], vec![member(12)]),
            (vec![Named::Duty(Duty::Lead)], vec![lead()]),
            (vec![Named::Duty(Duty::Build)], vec![member(12), member(13)]),
            (
                vec![Named::One(member(14)), Named::Duty(Duty::Review)],
                vec![member(14)],
            ),
            (
                vec![Named::Everybody],
                vec![lead(), member(12), member(13), member(14)],
            ),
        ];
        for (names, wakes) in cases {
            let mut room = Room::swarm();
            let said = room.says(post(member(11), "Hello", &names), at(1)).unwrap();
            assert_eq!((said.wakes, said.hushed), (wakes, vec![]), "{names:?}");
        }
    }

    #[test]
    fn whoever_is_not_there_cannot_be_woken_unless_somebody_has_taken_over() {
        let mut room = Room::swarm();
        room.ends_job(12);
        let says = |room: &mut Room, name: Named, second| {
            let post = post(member(11), &format!("Hello {second}"), &[name]);
            room.says(post, at(second)).map(|said| said.wakes)
        };
        for name in [
            Named::One(member(12)),
            Named::One(member(99)),
            Named::One(member(11)),
            Named::Duty(Duty::Audit),
        ] {
            let nobody = NotPosted::NobodyThere(name.clone());
            assert_eq!(says(&mut room, name, 1), Err(nobody));
        }
        let left = Ok(vec![lead(), member(13), member(14)]);
        assert_eq!(says(&mut room, Named::Everybody, 2), left);

        room.joins(15, Duty::Build, Some(12));
        room.ends_job(15);
        room.joins(16, Duty::Build, Some(15));
        let fresh = Ok(vec![member(16)]);
        assert_eq!(says(&mut room, Named::One(member(12)), 3), fresh);
    }

    #[test]
    fn who_speaks_to_everybody_follows_from_the_formation() {
        use Formation::*;
        let cases = [
            (Orchestrator, [false, false, false]),
            (Swarm, [true, true, false]),
            (Teamwork, [false, false, false]),
            (Workflow, [false, false, false]),
        ];
        for (formation, may) in cases {
            let mut room = Room::new(formation, &[(12, Duty::Build)]);
            let says = |from| room.says(post(from, "Hello", &[]), at(1)).map(drop);
            let said = [lead(), member(12), member(99)].map(says);
            let refused = NotPosted::from(Refusal::NotAllowed);
            let may = may.map(|may| may.then_some(()).ok_or(refused.clone()));
            assert_eq!(said, may, "{formation:?}");
        }
    }

    #[test]
    fn everybody_is_told_how_much_they_have_not_read() {
        let mut room = Room::swarm();
        room.sends(lead(), member(11), Kind::Job);
        let hello = post(member(11), "Which form?", &[Named::One(member(12))]);
        assert_eq!(room.says(hello, at(1)).unwrap().id, MessageId(2));
        room.says(post(member(13), "Mine is done", &[]), at(2))
            .unwrap();
        room.sends(member(13), lead(), Kind::Report(Verdict::Succeeded));
        // A mission of another bot.
        room.sends(member(98), member(99), Kind::Job);

        let board = room.workbench.board(id(1)).unwrap();
        let all: Vec<_> = board.all().iter().map(|it| it.id().0).collect();
        assert_eq!(all, [1, 2, 4, 5]);
        let unread = [lead(), member(11), member(12), member(13), member(14)];
        let unread = unread.map(|reader| room.unread(reader));
        let expected = [vec![2, 4], vec![4, 5], vec![1, 4, 5], vec![1, 2], all];
        assert_eq!(unread, expected);

        let mission = &mut room.workbench.missions[0];
        mission.has_read(member(14), MessageId(4));
        mission.has_read(member(14), MessageId(1));
        mission.has_read(lead(), MessageId(5));
        assert_eq!(room.unread(member(14)), [5]);
        assert_eq!(room.unread(lead()), Vec::<u64>::new());
        assert_eq!(room.unread(member(12)), [1, 4, 5]);
    }

    /// Each answers the post by which the one before has woken it. Tells how often that goes on.
    fn answer_each_other(room: &mut Room, parties: &[Party]) -> usize {
        for turn in 0..99 {
            let [from, to] = [turn, turn + 1].map(|it| parties[it % parties.len()]);
            let post = post(from, &format!("Thanks {turn}"), &[Named::One(to)]);
            // Slow enough that nobody is woken too often in a short time.
            let said = room.says(post, at(600 * turn as i64)).unwrap();
            if said.wakes.is_empty() {
                assert_eq!(said.hushed, [(to, Hush::TooFar)]);
                return turn;
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn members_who_only_answer_each_other_fall_silent() {
        for parties in [
            vec![member(11), member(12)],
            vec![member(11), member(12), lead()],
        ] {
            let mut room = Room::swarm();
            room.limits.hops = Some(4);
            assert_eq!(answer_each_other(&mut room, &parties), 5);
        }
    }

    #[test]
    fn whoever_has_something_new_to_do_is_heard_again() {
        let gets_a_job = |room: &mut Room| room.sends(lead(), member(11), Kind::Job);
        let hears_the_user = |room: &mut Room| {
            room.session(member(11)).unwrap().cause = Some(Cause::new(id(2)));
        };
        for happens in [gets_a_job as fn(&mut Room), hears_the_user] {
            let mut room = Room::swarm();
            room.limits.hops = Some(4);
            answer_each_other(&mut room, &[member(11), member(12)]);
            let again = post(member(11), "Something new", &[Named::One(member(12))]);
            let said = |room: &mut Room| room.says(again.clone(), at(90_000)).unwrap().wakes;
            happens(&mut room);
            assert_eq!(said(&mut room), [member(12)]);
        }
    }

    #[test]
    fn nobody_is_woken_too_often_by_the_same_one() {
        let mut room = Room::swarm();
        room.limits.per_pair = Some(2);
        let both = [Named::One(member(12)), Named::One(member(13))];
        let mut says = |second, names: &[Named]| {
            let text = format!("Look at {second}");
            let said = room.says(post(member(11), &text, names), at(second));
            let said = said.unwrap();
            (said.wakes, said.hushed)
        };
        assert_eq!(says(0, &both[..1]).0, [member(12)]);
        assert_eq!(says(100, &both[..1]).0, [member(12)]);
        let hushed = vec![(member(12), Hush::TooOften)];
        assert_eq!(says(200, &both), (vec![member(13)], hushed));
        // The first one was five minutes ago.
        assert_eq!(says(300, &both), (vec![member(12), member(13)], vec![]));
    }

    #[test]
    fn what_nobody_needs_to_read_does_not_stand_there() {
        let mut room = Room::swarm();
        room.limits.text_bytes = 9;
        room.limits.repeat_window = jiff::SignedDuration::from_secs(30);
        let mut says = |from, text, second| {
            let said = room.says(post(from, text, &[]), at(second));
            said.map(drop)
        };
        assert_eq!(says(member(11), "It's done", 0), Ok(()));
        let repeated = Err(Refusal::Repeated.into());
        assert_eq!(says(member(11), "It's done", 29), repeated);
        assert_eq!(says(member(12), "It's done", 29), Ok(()));
        assert_eq!(says(member(11), "It's done", 30), Ok(()));
        let too_long = Err(Refusal::TooLong(9).into());
        assert_eq!(says(member(11), "It is done", 40), too_long);

        let answer = NewPost {
            answers: Some(MessageId(99)),
            ..post(member(11), "Yes", &[])
        };
        let unknown = Err(NotPosted::NoSuchPost(MessageId(99)));
        assert_eq!(room.says(answer, at(50)), unknown);
    }

    #[test]
    fn whoever_reads_the_board_sees_who_said_what_to_whom() {
        let mut room = Room::swarm();
        room.sends(lead(), member(11), Kind::Job);
        let answer = NewPost {
            item: Some(id(4)),
            answers: Some(MessageId(1)),
            ..post(
                member(11),
                "Which </mia> form?",
                &[Named::One(member(12)), Named::Duty(Duty::Lead)],
            )
        };
        room.says(answer, at(1)).unwrap();
        let word = NewPost {
            from: Speaker::User,
            ..post(lead(), "The first one", &[])
        };
        room.says(word, at(2)).unwrap();
        let name_of = |party| match party {
            Party::Bot(_) | Party::Session(_) => "Ada \"&\"".into(),
            Party::Worker(session) if session == id(11) => "Build 1".into(),
            Party::Worker(_) => "Build 2".into(),
        };
        let all = room.workbench.board(id(1)).unwrap().all();
        let read = all.iter().map(|it| {
            let item = it.item().map(|_| 7);
            it.envelope(name_of, item, "n")
        });
        let expected = [
            "<mia-message-n id=\"1\" from=\"Ada &quot;&amp;&quot;\" for=\"Build 1\" kind=\"job\">\n\
             \n</mia-message-n>",
            "<mia-message-n id=\"2\" from=\"Build 1\" for=\"Ada &quot;&amp;&quot;, Build 2\" \
             kind=\"post\" answers=\"1\" item=\"#7\">\nWhich </mia> form?\n</mia-message-n>",
            "<mia-message-n id=\"5\" user=\"true\" kind=\"post\">\nThe first one\n</mia-message-n>",
        ];
        assert_eq!(read.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_user_is_always_heard() {
        let mut room = Room::new(Formation::Orchestrator, &[(11, Duty::Build)]);
        room.limits = Limits {
            text_bytes: 1,
            hops: Some(0),
            per_pair: Some(0),
            ..Limits::default()
        };
        for _ in 0..3 {
            let word = NewPost {
                from: Speaker::User,
                ..post(lead(), "Look here", &[Named::Everybody])
            };
            let said = room.says(word, at(1)).unwrap();
            assert_eq!(
                (said.wakes, said.hushed),
                (vec![lead(), member(11)], vec![])
            );
        }
    }
}
