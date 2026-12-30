//! The board of a mission, where all who take part in it talk with each other.

use jiff::Timestamp;
use mia_bridge::Reading;
use mia_domain::{
    Act, Board, Chain, Delivery, Duty, Hush, ItemState, Kind, Limits, MessageId, Mission,
    MissionId, Named, NewPost, OnBoard, Party, Refusal, Refused, Role, Session, SessionId,
    SessionState, Speaker, Words,
};
use uuid::Uuid;

use crate::{bots::is_same_name, core::Core, tools::Told};

/// How much of a board an agent gets to read at once, unless a single post is longer.
const READ_BYTES: usize = 32 * 1024;

/// How many posts an agent sees before and after the one that it asks for.
const AROUND: usize = 5;

const EVERYBODY: &str = "everybody";

const USER: &str = "user";

impl Core {
    /// Says something to everybody in the mission of a session, and wakes those whom it names.
    pub fn post_on_board(&mut self, sender: SessionId, new: mia_bridge::NewPost) -> Told {
        let refused = |why: String| format!("Nothing was posted: {why}.");
        let (from, board) = self.at_board(sender)?;
        let names = new.wakes.iter().map(|name| self.named(&board, name));
        let names = names.collect::<Result<_, _>>().map_err(refused)?;
        let item = new.item.map(|number| {
            let item = self.own_item_for(sender, number);
            item.map_err(|_| refused(format!("there is no item #{number}")))
        });
        let item = item.transpose()?;
        let cause = self.known(sender).ok().and_then(|session| session.cause);
        let chain = cause.and_then(|cause| self.chain(cause.chain));
        if chain.is_some_and(Chain::is_stopped) {
            return Err(refused(Refusal::Stopped.to_string()));
        }
        let new = NewPost {
            from: Speaker::Party(from),
            words: new.text.into(),
            names,
            item,
            answers: new.answers,
        };
        let mission = board.mission().id;
        let id = self.ledger.next_message_id();
        let limits: Limits = self.setting(Limits::NAME);
        let board = self
            .ledger
            .workbench()
            .board(mission)
            .expect("it was just there");
        let admitted = board.admit(id, new, &limits, self.now());
        let (post, hushed) = admitted.map_err(|why| refused(why.to_string()))?;

        let (text, wakes, at) = (post.words.text.clone(), post.wakes.clone(), post.at);
        self.ledger.add(post);
        if !wakes.is_empty()
            && let Some(program) = self.programs.get_mut(&sender)
        {
            program.woke_on_board = Some(at);
        }
        for to in &wakes {
            // The board has let it through already.
            let _ = self.post(sender, *to, Kind::Post(id), text.clone(), item);
        }
        let mut told = format!("It stands on the board with the number {}", id.0);
        told += &match &wakes[..] {
            [] => " and wakes nobody.".into(),
            wakes => format!(
                " and wakes {}. An answer to you arrives by itself as a message, so end your turn \
                 unless you have something else to do.",
                self.names_of(wakes)
            ),
        };
        for (party, hush) in hushed {
            let why = match hush {
                Hush::TooOften => "you have woken it too often in a short time",
                Hush::TooFar => {
                    "for a long time there have only been answers to answers. Do something about \
                     it yourself, or leave it at that"
                }
            };
            told += &format!(" It does not wake `{}`: {why}.", self.name_of(party));
        }
        Ok((Act::Posted(mission, id), told + &self.unread_note(sender)))
    }

    /// The user says something to everybody in a mission. Those whom they name hear it as their
    /// own words.
    pub fn post_as_user(
        &mut self,
        mission: MissionId,
        words: Words,
        names: Vec<Named>,
        answers: Option<MessageId>,
    ) -> Result<(), Refused> {
        if words.is_empty() {
            return Err(Refused::Empty);
        }
        {
            let workbench = self.ledger.workbench();
            let known = workbench.mission(mission).filter(|it| !it.is_over());
            if workbench.is_paused(known.ok_or(Refused::Gone)?.space) {
                return Err(Refused::BotPaused);
            }
        }
        let new = NewPost {
            from: Speaker::User,
            words: words.clone(),
            names,
            item: None,
            answers,
        };
        let id = self.ledger.next_message_id();
        let limits: Limits = self.setting(Limits::NAME);
        let board = self
            .ledger
            .workbench()
            .board(mission)
            .ok_or(Refused::Gone)?;
        let admitted = board.admit(id, new, &limits, self.now());
        let (post, _) = admitted.map_err(|_| Refused::Gone)?;
        let mut hear = Vec::new();
        for party in &post.wakes {
            hear.push(match *party {
                Party::Bot(space) => self.home(space)?,
                Party::Session(session) | Party::Worker(session) => session,
            });
        }
        // Without its pictures nothing is said.
        for session in &hear {
            self.take_pictures(*session, &words)?;
        }
        self.ledger.add(post);
        for session in hear {
            let prompt = self.add_prompt(session, words.clone(), None)?;
            if let Ok(session) = self.existing(session) {
                session.queue.is_posted(prompt, id);
            }
        }
        Ok(())
    }

    /// What stands on the board of the mission of a session.
    pub fn read_board(&mut self, reader: SessionId, reading: Reading) -> Told {
        let (party, board) = self.at_board(reader)?;
        // The ones that are wanted most come first.
        let mut entries = match &reading {
            Reading::New => board.unread(party),
            Reading::By(name) => {
                let by = self.speaker(&board, name);
                let by = by.ok_or_else(|| {
                    format!("Nothing was read: {}.", self.nobody_called(&board, name))
                })?;
                let mut entries = board.all();
                entries.retain(|entry| entry.from() == by);
                entries.reverse();
                entries
            }
            Reading::Around(number) => {
                let mut entries = board.all();
                let at = entries.iter().position(|entry| entry.id() == *number);
                let at = at.ok_or_else(|| {
                    format!("Nothing was read: there is no {} on the board.", number.0)
                })?;
                entries.truncate(at + AROUND + 1);
                entries.drain(..at.saturating_sub(AROUND));
                entries.sort_by_key(|entry| entry.id().0.abs_diff(number.0));
                entries
            }
        };
        let (texts, left) = self.as_read(&mut entries);
        let mission = board.mission().id;
        let last = entries.last().map(OnBoard::id);
        if let (Reading::New, Some(last)) = (&reading, last)
            && let Some(mission) = self.ledger.edit::<Mission>(mission)
        {
            mission.has_read(party, last);
        }
        let more = match (&reading, left) {
            _ if texts.is_empty() => "There is nothing.".into(),
            (_, 0) => String::new(),
            (Reading::New, left) => {
                format!("\n\n{left} more are new to you. Call `read_board` again for them.")
            }
            (_, left) => format!("\n\n{left} more did not fit in here."),
        };
        Ok((Act::ReadBoard(mission), texts + &more))
    }

    /// Keeps the first of these, as many as an agent gets at once, and puts them in the order in
    /// which they were said. Returns their texts, and how many are left.
    fn as_read(&self, entries: &mut Vec<OnBoard>) -> (String, usize) {
        let workbench = self.ledger.workbench();
        let nonce = Uuid::new_v4().simple().to_string();
        let envelope = |entry: &OnBoard| {
            let item = entry.item().and_then(|item| workbench.item(item));
            let item = item.map(|item| item.number);
            entry.envelope(|party| self.name_of(party), item, &nonce[..12])
        };
        let (mut texts, mut length) = (Vec::new(), 0);
        for entry in &*entries {
            let text = envelope(entry);
            length += text.len();
            if length > READ_BYTES && !texts.is_empty() {
                break;
            }
            texts.push((entry.id(), text));
        }
        let left = entries.len() - texts.len();
        entries.truncate(texts.len());
        entries.sort_by_key(OnBoard::id);
        texts.sort_by_key(|(id, _)| *id);
        let texts: Vec<_> = texts.into_iter().map(|(_, text)| text).collect();
        (texts.join("\n\n"), left)
    }

    /// What is said about the board with everything else that a session gets.
    pub fn unread_note(&self, session: SessionId) -> String {
        let unread = self.at_board(session);
        match unread.map_or(0, |(party, board)| board.unread(party).len()) {
            0 => String::new(),
            unread => format!(
                "\n\n(Mia: {unread} on the board of the mission are new to you. `read_board` shows \
                 them.)"
            ),
        }
    }

    /// Who speaks in a session, and the board on which that is.
    pub fn at_board(&self, session: SessionId) -> Result<(Party, Board<'_>), &'static str> {
        let workbench = self.ledger.workbench();
        let known = self.known(session).map_err(|_| "This session is over.")?;
        let (party, mission) = match known.role {
            Role::Home(_) | Role::Run { .. } => {
                let mission = workbench.mission_of_session(session);
                let party = mission.map_or(Party::Session(session), Mission::owner_party);
                (party, mission)
            }
            Role::Worker { .. } => (Party::Worker(session), workbench.mission_of(session)),
            Role::Direct => return Err("This session has no bot."),
        };
        let mission = mission.filter(|mission| !mission.is_over() && mission.is_at_board(party));
        let board = mission.and_then(|mission| workbench.board(mission.id));
        board
            .map(|board| (party, board))
            .ok_or("Nothing was done: you take part in no mission that has a board.")
    }

    /// Whom an agent means by a name.
    fn named(&self, board: &Board, name: &str) -> Result<Named, String> {
        let there = board.there();
        let is_meant = |party: &&Party| is_same_name(&self.name_of(**party), name);
        let one = there.iter().find(is_meant).copied().map(Named::One);
        let duty = || {
            let mission = board.mission();
            let mut duties = [Duty::Lead].into_iter().chain(mission.duties());
            let duty = duties.find(|duty| is_same_name(duty.name(&mission.terms.duties), name));
            duty.map(Named::Duty)
        };
        let everybody = || is_same_name(EVERYBODY, name).then_some(Named::Everybody);
        // Somebody may have taken over from them.
        let gone = || match self.speaker(board, name) {
            Some(Speaker::Party(party)) => Some(Named::One(party)),
            _ => None,
        };
        let named = one.or_else(duty).or_else(everybody).or_else(gone);
        named.ok_or_else(|| self.nobody_called(board, name))
    }

    /// Who speaks or has spoken under this name.
    fn speaker(&self, board: &Board, name: &str) -> Option<Speaker> {
        if is_same_name(USER, name) {
            return Some(Speaker::User);
        }
        let mission = board.mission();
        let members = mission.members.iter().rev();
        let members = members.map(|member| Party::Worker(member.session));
        let mut parties = members.chain([mission.owner_party()]);
        let party = parties.find(|party| is_same_name(&self.name_of(*party), name));
        party.map(Speaker::Party)
    }

    fn nobody_called(&self, board: &Board, name: &str) -> String {
        let there = self.names_of(&board.there());
        format!("nobody here is called `{name}`. Those who are there: {there}")
    }

    fn names_of(&self, parties: &[Party]) -> String {
        let names = parties.iter().map(|it| format!("`{}`", self.name_of(*it)));
        names.collect::<Vec<_>>().join(", ")
    }

    /// Whether a session has woken somebody on its board since then, and something can still
    /// come of that.
    pub fn awaits_board(&self, session: &Session, since: Timestamp) -> bool {
        let Ok((own, board)) = self.at_board(session.id) else {
            return false;
        };
        let has_woken = match self.programs.get(&session.id) {
            Some(program) => program.woke_on_board.is_some_and(|at| at >= since),
            None => board.all().into_iter().any(|entry| match entry {
                OnBoard::Post(post) => {
                    post.from == Speaker::Party(own) && !post.wakes.is_empty() && post.at >= since
                }
                OnBoard::Message(_) => false,
            }),
        };
        has_woken && self.board_is_stirring(&board, own)
    }

    fn board_is_stirring(&self, board: &Board, except: Party) -> bool {
        let workbench = self.ledger.workbench();
        let mission = board.mission();
        let questions = workbench.open_questions();
        let others = board.there().into_iter().filter(|party| *party != except);
        let is_coming = |party: Party| {
            workbench.messages.iter().any(|message| {
                let on_its_way =
                    message.delivery.is_open() || message.delivery == Delivery::HandedOver;
                message.to == party && message.kind.wakes() && on_its_way
            })
        };
        let is_busy = |party: Party| {
            is_coming(party)
                || questions.iter().any(|it| it.from == party)
                || self
                    .reader(party)
                    .and_then(|id| workbench.session(id))
                    .is_some_and(|other| {
                        self.is_at_work(other.id)
                            || !other.queue.is_empty()
                            || !other.page_requests.open().is_empty()
                            || other.state == SessionState::Stopped { interrupted: true }
                            || workbench.items.iter().any(|item| {
                                item.asker == Some(other.id)
                                    && matches!(item.state(), ItemState::NeedsYou(_))
                            })
                    })
        };
        others.into_iter().any(is_busy)
            || self.worktrees.is_busy_in(mission)
            || workbench.parts_of(mission.id).any(|item| {
                !item.is_closed()
                    && item
                        .part
                        .as_ref()
                        .is_some_and(|part| part.gate.waits_for_mia())
            })
    }
}
