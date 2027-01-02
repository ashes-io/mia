use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

use jiff::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    AgentId, AgentSettings, Automation, AutomationId, Bot, BotId, Chain, ChainId, Contents,
    Decision, Delivery, Item, ItemId, ItemState, Landing, LandingState, Limit, Message, MessageId,
    Mission, MissionId, Outcome, PageId, PageRequest, Party, PictureId, Post, Presence, Project,
    ProjectId, Proposal, Role, Session, SessionId, SessionState, Setback, SharedList, Space,
    Standstill, Verdict, Wish,
};

/// Everything mia knows at one moment, each list in the order its entries were first saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workbench {
    pub projects: Vec<Project>,
    pub bots: Vec<Bot>,
    pub sessions: Vec<Session>,
    pub items: Vec<Item>,
    pub chains: SharedList<Chain>,
    pub messages: SharedList<Message>,
    /// What stands on the boards of missions.
    pub posts: SharedList<Post>,
    pub automations: Vec<Automation>,
    pub missions: Vec<Mission>,
    pub proposals: Vec<Proposal>,
    /// The parts of the settings by name. Only the owner of a part knows its form.
    pub settings: BTreeMap<String, Value>,
}

/// What goes on, sorted by what it asks of the user. Each piece of work is listed once.
#[derive(Debug, Default, PartialEq)]
pub struct Overview<'a> {
    /// Whoever has waited longest comes first.
    pub needs_you: Vec<Need<'a>>,
    // The newest come first in all that follow.
    pub in_progress: Vec<Work<'a>>,
    pub waiting: Vec<Work<'a>>,
    pub planned: Vec<Work<'a>>,
    /// Sessions that belong to no item and in which nothing goes on. A bot's Home is not among
    /// them, because the user finds it at the bot.
    pub quiet: Vec<&'a Session>,
    pub closed: Vec<&'a Item>,
}

/// Something that cannot go on until the user acts.
#[derive(Clone, Debug, PartialEq)]
pub enum Need<'a> {
    Decision {
        item: &'a Item,
        decision: &'a Decision,
    },
    /// A worker's job is over, and its changes are neither where they belong nor discarded. While
    /// its item waits for a decision, that stands for both.
    Changes {
        worker: &'a Session,
        landing: &'a Landing,
    },
    /// The agent has a dialog open, or its last turn failed.
    Session(&'a Session),
    /// It fails, maybe for the tenth time, and goes on trying.
    Automation {
        automation: &'a Automation,
        setback: &'a Setback,
    },
    /// A chain has reached a limit. Nothing in it moves until the user lets it go on or stops it.
    Chain { chain: &'a Chain, limit: Limit },
    /// A mission does not get on.
    Mission {
        mission: &'a Mission,
        why: Standstill<'a>,
    },
    /// A mission begins only once the user has agreed to it.
    Proposal(&'a Proposal),
    /// Nobody knows whether the agent has got these messages, so only the user sends them again.
    Unconfirmed {
        to: Party,
        messages: Vec<&'a Message>,
    },
    /// Workers whose jobs were cut off when mia ended.
    CutOff(Vec<&'a Session>),
    /// An agent cannot do something in the browser by itself. It goes on with what it can.
    Page {
        session: &'a Session,
        request: &'a PageRequest,
    },
}

/// Something that the user can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Matter {
    Session(SessionId),
    Page(SessionId, PageId),
    Item(ItemId),
    Automation(AutomationId),
    Chain(ChainId),
    Mission(MissionId),
}

/// Something that goes on without the user.
#[derive(Clone, Debug, PartialEq)]
pub enum Work<'a> {
    Item {
        item: &'a Item,
        /// Those that are running, or else the last one.
        workers: Vec<&'a Session>,
    },
    /// A session that belongs to no item of the overview.
    Session(&'a Session),
}

/// What goes on without the user, and so needs mia to go on too.
#[derive(Debug, Default, PartialEq)]
pub struct UnderWay<'a> {
    /// The sessions in which an agent is in the middle of something. The end of mia cuts it off.
    pub at_work: Vec<&'a Session>,
    /// Those that go on when a limit ends.
    pub waiting: Vec<&'a Session>,
    /// The automations that will wake a bot.
    pub planned: Vec<&'a Automation>,
}

impl UnderWay<'_> {
    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

impl Need<'_> {
    pub fn since(&self) -> Timestamp {
        match self {
            Self::Decision { item, .. } => item.since(),
            Self::Changes { landing, .. } => landing.since,
            Self::Session(session) => session.since,
            Self::Automation { setback, .. } => setback.since,
            Self::Chain { chain, .. } => chain.since(),
            Self::Mission { mission, why } => match why {
                Standstill::Hurdle { since, .. } => *since,
                _ => mission.since(),
            },
            Self::Proposal(proposal) => proposal.since,
            Self::Unconfirmed { messages, .. } => earliest(messages.iter().map(|it| it.sent_at)),
            Self::CutOff(workers) => earliest(workers.iter().map(|worker| worker.since)),
            Self::Page { request, .. } => request.since,
        }
    }

    /// Where the user can do something about it.
    pub fn matter(&self) -> Matter {
        match self {
            Self::Decision { item, .. } => Matter::Item(item.id),
            Self::Changes {
                worker: session, ..
            }
            | Self::Session(session) => Matter::Session(session.id),
            Self::Page { session, request } => match request.wish {
                Wish::Page { page, .. } => Matter::Page(session.id, page),
                Wish::Permit(_) => Matter::Session(session.id),
            },
            Self::Automation { automation, .. } => Matter::Automation(automation.id),
            Self::Chain { chain, .. } => Matter::Chain(chain.id),
            Self::Mission { mission, .. } => Matter::Mission(mission.id),
            Self::Proposal(proposal) => Matter::Session(proposal.session),
            Self::Unconfirmed { messages, .. } => Matter::Chain(messages[0].chain),
            Self::CutOff(workers) => Matter::Session(workers[0].id),
        }
    }

    /// Whether the user meets it with this bot, too.
    pub fn concerns(&self, bot: BotId, workbench: &Workbench) -> bool {
        self.is_in(Scope::Bot(bot), workbench)
    }

    fn is_in(&self, scope: Scope, workbench: &Workbench) -> bool {
        if let Scope::Session(sid) = scope {
            return match self {
                Self::Decision { item, .. } => {
                    item.asker == Some(sid) || workbench.item_belongs_to_session(item, sid)
                }
                Self::Changes { worker, .. } => {
                    worker.id == sid || workbench.worker_belongs_to_session(worker, sid)
                }
                Self::Session(session) | Self::Page { session, .. } => {
                    session.id == sid || workbench.worker_belongs_to_session(session, sid)
                }
                Self::Automation { automation, .. } => {
                    automation.run.as_ref().and_then(|run| run.session()) == Some(sid)
                        || workbench
                            .home(automation.space)
                            .is_some_and(|home| home.id == sid)
                }
                Self::Chain { chain, .. } => workbench
                    .messages
                    .iter()
                    .filter(|it| it.chain == chain.id)
                    .any(|message| {
                        [message.from, message.to]
                            .into_iter()
                            .any(|party| workbench.party_belongs_to_session(party, sid))
                    }),
                Self::Mission { mission, .. } => {
                    workbench
                        .mission_owner_session(mission)
                        .is_some_and(|owner| owner.id == sid)
                        || mission.member(sid).is_some()
                }
                Self::Proposal(proposal) => proposal.session == sid,
                Self::Unconfirmed { to, .. } => workbench.party_belongs_to_session(*to, sid),
                Self::CutOff(workers) => workers.iter().any(|worker| {
                    worker.id == sid || workbench.worker_belongs_to_session(worker, sid)
                }),
            };
        }
        match self {
            Self::Decision { item, .. } => scope.has(Some(item.owner)),
            Self::Changes { worker, .. } => scope.has(worker.space()),
            Self::Session(session) | Self::Page { session, .. } => scope.has(session.space()),
            Self::Automation { automation, .. } => scope.has(Some(automation.space)),
            Self::Chain { chain, .. } => {
                let mut messages = workbench.messages.iter().filter(|it| it.chain == chain.id);
                messages.any(|message| {
                    let parties = [message.from, message.to];
                    parties
                        .map(|it| workbench.space_of(it))
                        .into_iter()
                        .any(|it| scope.has(it))
                })
            }
            Self::Mission { mission, .. } => scope.has(Some(mission.space)),
            Self::Proposal(proposal) => scope.has(Some(proposal.space)),
            Self::Unconfirmed { to, .. } => scope.has(workbench.space_of(*to)),
            Self::CutOff(workers) => workers.iter().any(|worker| scope.has(worker.space())),
        }
    }
}

/// Whose affairs are looked at.
#[derive(Clone, Copy)]
enum Scope {
    Everyone,
    Bot(BotId),
    Space(Space),
    Session(SessionId),
}

impl Scope {
    /// Whether something in this space belongs to it. What the user does without a bot has none.
    fn has(self, space: Option<Space>) -> bool {
        match self {
            Self::Everyone => true,
            Self::Bot(bot) => space.is_some_and(|space| space.bot == bot),
            Self::Space(own) => space == Some(own),
            Self::Session(_) => false,
        }
    }

    fn includes_session(self, session: &Session, workbench: &Workbench) -> bool {
        match self {
            Self::Session(sid) => {
                session.id == sid || workbench.worker_belongs_to_session(session, sid)
            }
            _ => self.has(session.space()),
        }
    }
}

fn ids_in(value: &Value, found: &mut Vec<PictureId>) {
    match value {
        Value::String(text) => found.extend(text.parse::<Uuid>().map(PictureId::from)),
        Value::Array(values) => values.iter().for_each(|it| ids_in(it, found)),
        Value::Object(values) => values.values().for_each(|it| ids_in(it, found)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn earliest(times: impl Iterator<Item = Timestamp>) -> Timestamp {
    times.min().unwrap_or_default()
}

impl Work<'_> {
    pub fn since(&self) -> Timestamp {
        match self {
            Self::Item { item, .. } => item.since(),
            Self::Session(session) => session.stirred(),
        }
    }
}

impl Workbench {
    /// The pictures of the user's own that somebody has, that stand on a board, or that are part of
    /// a setting, such as words that are not sent yet. Any id in a setting may be that of a picture.
    pub fn pictures(&self) -> impl Iterator<Item = PictureId> {
        let bots = self.bots.iter().filter_map(|bot| bot.portrait.picture());
        let sessions = self
            .sessions
            .iter()
            .filter_map(|session| session.portrait?.picture());
        let members = self
            .missions
            .iter()
            .flat_map(|mission| &mission.members)
            .filter_map(|member| member.portrait.picture());
        let posts = self.posts.iter().flat_map(|post| &post.words.pictures);
        let mut named = Vec::new();
        self.settings.values().for_each(|it| ids_in(it, &mut named));
        bots.chain(sessions)
            .chain(members)
            .chain(posts.copied())
            .chain(named)
    }

    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// A part of the settings, or its usual values if the user has not set it or it cannot be read.
    pub fn part<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let kept = self.settings.get(name);
        kept.and_then(|kept| T::deserialize(kept).ok())
            .unwrap_or_default()
    }

    /// Whether a worker is somebody in its own right, and not just a worker of its bot.
    pub fn has_own_name(&self, session: &Session) -> bool {
        session.portrait.is_some()
            || session.position.is_some()
            || self.mission_of(session.id).is_some()
    }

    /// What the project of a session, of a space or of what is in one is called.
    pub fn project_name(&self, project: Option<ProjectId>) -> Option<String> {
        Some(self.project(project?)?.name.clone())
    }

    pub fn bot(&self, id: BotId) -> Option<&Bot> {
        self.bots.iter().find(|bot| bot.id == id)
    }

    /// Whether `bot` exists and has zero remaining sessions, items, automations, missions or
    /// proposals anywhere in the workbench.
    pub fn is_bot_orphaned(&self, bot: BotId) -> bool {
        self.bot(bot).is_some()
            && !self
                .sessions
                .iter()
                .any(|session| session.bot() == Some(bot))
            && !self.items.iter().any(|item| item.owner.bot == bot)
            && !self
                .automations
                .iter()
                .any(|automation| automation.space.bot == bot)
            && !self.missions.iter().any(|mission| mission.space.bot == bot)
            && !self
                .proposals
                .iter()
                .any(|proposal| proposal.space.bot == bot)
    }

    pub fn session(&self, id: SessionId) -> Option<&Session> {
        self.sessions.iter().find(|session| session.id == id)
    }

    /// All non-archived sessions working in or belonging to `project`, in workbench order.
    pub fn project_sessions(&self, project: ProjectId) -> Vec<&Session> {
        self.sessions
            .iter()
            .filter(|session| !session.archived && session.in_project(project))
            .collect()
    }

    /// Archived sessions belonging to `project` that are neither in an ongoing mission nor holding
    /// the landing of a mission.
    pub fn archived_project_sessions(&self, project: ProjectId) -> Vec<&Session> {
        self.sessions
            .iter()
            .filter(|session| {
                session.archived
                    && session.in_project(project)
                    && self.mission_of(session.id).is_none_or(Mission::is_over)
                    && self.landed_mission(session.id).is_none()
            })
            .collect()
    }

    /// Active sessions and unreplaced mission members currently working or needing the user in
    /// `project`.
    pub fn active_project_roles(&self, project: ProjectId, now: Timestamp) -> Vec<&Session> {
        let mut roles: BTreeMap<SessionId, &Session> = BTreeMap::new();
        for session in self.project_sessions(project) {
            if self.landed_mission(session.id).is_none()
                && (session.state.is_running() || session.state.needs_user(now))
            {
                roles.insert(session.id, session);
            }
        }
        for mission in self
            .missions
            .iter()
            .filter(|mission| mission.space.project == Some(project) && !mission.is_over())
        {
            for member in &mission.members {
                let is_replaced = mission
                    .members
                    .iter()
                    .any(|other| other.takes_over == Some(member.session));
                if !is_replaced
                    && let Some(session) = self.session(member.session).filter(|s| !s.archived)
                {
                    roles.insert(session.id, session);
                }
            }
        }
        roles.into_values().collect()
    }

    /// The session whose changes are looked through for a whole `project`: the latest that has or
    /// had a copy of its own. If that is gone, it is one that works in the project's own folder.
    pub fn changes_session_in(&self, project: ProjectId) -> Option<&Session> {
        let landing = |mission: &Mission| match mission.space.project == Some(project) {
            true => mission.landing.and_then(|id| self.session(id)),
            false => None,
        };
        let latest = |fits: fn(&Session) -> bool| {
            let mut sessions = self.sessions.iter().rev();
            sessions.find(|it| !it.archived && it.in_project(project) && fits(it))
        };
        let has_copy = |it: &Session| it.worktree.is_some() || it.landing.is_some();
        let own = self.missions.iter().rev().find_map(landing);
        let own = own.or_else(|| latest(has_copy));
        let is_there = own.is_some_and(|it| it.worktree.is_some());
        let in_place = (!is_there).then(|| latest(Session::changes_in_place));
        in_place.flatten().or(own)
    }

    /// Open proposals belonging to `project` whose proposing session is not archived.
    pub fn project_proposals(&self, project: ProjectId) -> impl Iterator<Item = &Proposal> {
        self.proposals.iter().filter(move |proposal| {
            let session = self.session(proposal.session);
            session.is_none_or(|s| !s.archived)
                && (proposal.space.project == Some(project)
                    || session.is_some_and(|s| s.in_project(project)))
        })
    }

    /// Whether `id` can be deleted without tearing away an active mission host/lead or a mission's
    /// landing holder.
    pub fn can_delete_session(&self, id: SessionId) -> bool {
        let Some(session) = self.session(id) else {
            return false;
        };
        self.mission_led_from(session).is_none()
            && self.mission_of_session(id).is_none()
            && self.landed_mission(id).is_none()
    }

    /// Whether the user may archive, unarchive or delete `id` outside an ongoing or landed
    /// mission.
    pub fn is_session_manageable(&self, id: SessionId) -> bool {
        self.can_delete_session(id) && self.mission_of(id).is_none_or(Mission::is_over)
    }

    pub fn item(&self, id: ItemId) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn automation(&self, id: AutomationId) -> Option<&Automation> {
        self.automations
            .iter()
            .find(|automation| automation.id == id)
    }

    /// Ids count up and messages are never moved, so this stays quick however many there are.
    pub fn message(&self, id: MessageId) -> Option<&Message> {
        self.messages.at_key(&id, |message| message.id)
    }

    /// All unarchived Home sessions of a bot in `space`, in workbench order.
    pub fn homes(&self, space: Space) -> impl Iterator<Item = &Session> {
        self.sessions
            .iter()
            .filter(move |session| !session.archived && session.role == Role::Home(space))
    }

    /// The primary unarchived Home session of a bot in `space`: fallback space-level inbox for
    /// inter-bot mail addressed by bot name, `RunIn::Home` automations, and legacy records. One
    /// whose agent the user has blocked is the last choice.
    pub fn home(&self, space: Space) -> Option<&Session> {
        let first = self.homes(space).next()?;
        if self.homes(space).nth(1).is_none() {
            return Some(first);
        }
        let agents = self.settings.get(AgentSettings::NAME);
        let agents = agents.and_then(|it| AgentSettings::deserialize(it).ok());
        let agents = agents.unwrap_or_default();
        let able = |home: &&Session| !agents.is_blocked(&home.agent.agent);
        self.homes(space).find(able).or(Some(first))
    }

    /// The session that currently receives messages addressed to `party`.
    pub fn session_for_party(&self, party: Party) -> Option<&Session> {
        match party {
            Party::Bot(space) => self.home(space),
            Party::Session(id) => self
                .session(id)
                .filter(|it| !it.archived && matches!(it.role, Role::Home(_) | Role::Run { .. })),
            Party::Worker(id) => self.session(id).filter(|it| it.is_worker()),
        }
    }

    /// Whether `session` receives messages addressed to `party`. Only the space's primary Home
    /// receives `Party::Bot(space)`; sibling Homes receive strictly their own `Party::Session`.
    pub fn receives(&self, session: &Session, party: Party) -> bool {
        if session.archived {
            return false;
        }
        match party {
            Party::Session(id) => {
                session.id == id && matches!(session.role, Role::Home(_) | Role::Run { .. })
            }
            Party::Worker(id) => session.id == id && session.is_worker(),
            Party::Bot(space) => self.home(space).is_some_and(|home| home.id == session.id),
        }
    }

    /// Whether the user may pick a work mode and start a new mission from `session`.
    pub fn can_start_mission(&self, session: SessionId) -> bool {
        let Some(known) = self.session(session) else {
            return false;
        };
        if known.archived {
            return false;
        }
        let Role::Home(space) = known.role else {
            return false;
        };
        let Some(project) = space.project.and_then(|id| self.project(id)) else {
            return false;
        };
        project.trusted && self.mission_of_session(session).is_none()
    }

    /// Whether `worker` belongs to the line of work of `session` (either as a direct worker
    /// spawned by `session`, a member/landing holder of a mission hosted or led by `session`, or a
    /// legacy worker without a recorded parent on the space's primary Home).
    pub fn worker_belongs_to_session(&self, worker: &Session, session: SessionId) -> bool {
        if !worker.is_worker() || worker.id == session {
            return false;
        }
        if let Some(mission) = self.mission_of(worker.id) {
            return self
                .mission_owner_session(mission)
                .is_some_and(|owner| owner.id == session)
                || mission.lead().is_some_and(|lead| lead.session == session);
        }
        if let Some(mission) = self.landed_mission(worker.id) {
            return self
                .mission_owner_session(mission)
                .is_some_and(|owner| owner.id == session);
        }
        match worker.parent() {
            Some(parent) => parent == session,
            None => worker
                .space()
                .and_then(|space| self.home(space))
                .is_some_and(|home| home.id == session),
        }
    }

    /// All workers belonging to the line of work of `session`.
    pub fn workers_of_session(&self, session: SessionId) -> impl Iterator<Item = &Session> {
        self.sessions
            .iter()
            .filter(move |worker| self.worker_belongs_to_session(worker, session))
    }

    fn party_belongs_to_session(&self, party: Party, session: SessionId) -> bool {
        self.session_for_party(party).is_some_and(|target| {
            target.id == session || self.worker_belongs_to_session(target, session)
        })
    }

    /// All spaces of a bot: the one without a project first, then those in projects in the order
    /// in which it came there. In a project it has one as long as it has a Home there.
    pub fn spaces_of(&self, bot: BotId) -> impl Iterator<Item = Space> {
        let in_projects = self
            .with_home()
            .filter(move |space| space.bot == bot && space.project.is_some());
        std::iter::once(Space::without_project(bot)).chain(in_projects)
    }

    fn with_home(&self) -> impl Iterator<Item = Space> {
        let mut seen = HashSet::new();
        let roles = self.sessions.iter().map(|session| session.role);
        roles.filter_map(move |role| match role {
            Role::Home(space) if seen.insert(space) => Some(space),
            _ => None,
        })
    }

    /// The spaces of all bots in a project, in the order in which they came there.
    pub fn spaces_in(&self, project: ProjectId) -> impl Iterator<Item = Space> {
        self.with_home()
            .filter(move |space| space.project == Some(project))
    }

    /// What is lost if these spaces go.
    pub fn contents_of(&self, spaces: &[Space]) -> Contents {
        let sessions = self.sessions.iter().filter_map(Session::space);
        let open = self.items.iter().filter(|item| !item.is_closed());
        let automations = self.automations.iter().map(|it| it.space);
        let missions = self.missions.iter().map(|it| it.space);
        let is_there = |space: &Space| spaces.contains(space);
        Contents {
            sessions: sessions.filter(is_there).count(),
            open_items: open.map(|item| item.owner).filter(is_there).count(),
            automations: automations.filter(is_there).count(),
            missions: missions.filter(is_there).count(),
        }
    }

    pub fn has_space(&self, space: Space) -> bool {
        self.bot(space.bot).is_some()
            && (space.project.is_none() || self.with_home().any(|it| it == space))
    }

    /// Whether nothing runs there, because the user has paused the bot, there or everywhere.
    pub fn is_paused(&self, space: Space) -> bool {
        let bot = self.bot(space.bot);
        bot.is_none_or(|bot| bot.paused || bot.paused_in.contains(&space.project))
    }

    /// The sessions an item was worked on in, the first one first.
    pub fn workers(&self, item: ItemId) -> impl DoubleEndedIterator<Item = &Session> {
        self.sessions
            .iter()
            .filter(move |session| session.item() == Some(item))
    }

    /// Where the user can follow an item: a running worker, or else the last one, or else the
    /// session that owns the item, or else the primary Home of its space.
    pub fn session_of(&self, item: &Item) -> Option<&Session> {
        let running = self
            .workers(item.id)
            .rfind(|worker| !worker.archived && worker.state.is_running());
        running
            .or_else(|| self.workers(item.id).rfind(|worker| !worker.archived))
            .or_else(|| {
                item.session
                    .and_then(|id| self.session(id))
                    .filter(|session| !session.archived)
            })
            .or_else(|| self.home(item.owner))
    }

    /// The item with a question of this session's that the user has not answered yet.
    pub fn asked_by(&self, session: SessionId) -> Option<&Item> {
        let is_open = |item: &&Item| matches!(item.state(), ItemState::NeedsYou(_));
        let mut open = self.items.iter().filter(is_open);
        open.find(|item| item.asker == Some(session))
    }

    /// How a bot is doing, taking all its spaces together.
    pub fn presence(&self, bot: &Bot, now: Timestamp) -> Presence {
        let spaces = self.spaces_of(bot.id);
        let all = spaces.map(|space| self.presence_in(space, now));
        all.max().unwrap_or(Presence::Idle)
    }

    /// How a bot is doing in one space, taking all its sessions and items there together.
    pub fn presence_in(&self, space: Space, now: Timestamp) -> Presence {
        if self.is_paused(space) {
            return Presence::Paused;
        }
        let asks = self
            .items
            .iter()
            .any(|item| item.owner == space && matches!(item.state(), ItemState::NeedsYou(_)));
        let mut own = self
            .sessions
            .iter()
            .filter(|it| !it.archived && it.space() == Some(space));
        let asks = asks || own.any(Session::is_undecided);
        let mut automations = self.automations.iter().filter(|it| it.space == space);
        let fails = automations.any(|automation| automation.complaint().is_some());
        let sessions = self
            .sessions
            .iter()
            .filter(|session| {
                !session.archived && session.space() == Some(space) && !self.is_failed_run(session)
            })
            .map(|session| Presence::of(&session.state, now));
        let needs_user = asks || !self.other_needs(Scope::Space(space)).is_empty();
        sessions
            .chain(needs_user.then_some(Presence::NeedsYou))
            .chain(fails.then_some(Presence::Failed))
            .max()
            .unwrap_or(Presence::Idle)
    }

    /// Whether a session is one of those in which an automation has failed. The automation speaks
    /// for all of them, so that the user hears of it once and not after each run.
    fn is_failed_run(&self, session: &Session) -> bool {
        let Role::Run { automation, .. } = session.role else {
            return false;
        };
        let has_failed = matches!(
            session.state,
            SessionState::CannotStart(_) | SessionState::Idle(Some(Outcome::Failed { .. }))
        );
        has_failed && self.automation(automation).is_some()
    }

    /// How many messages wait to be given to the agent of a session.
    pub fn waiting_mail(&self, session: &Session) -> usize {
        self.messages
            .iter()
            .filter(|message| {
                message.delivery == Delivery::Waiting && self.receives(session, message.to)
            })
            .count()
    }

    /// When the usage limit of an agent ends, if one of its sessions has reached one. That stays so
    /// when its program ends.
    pub fn limited_until(&self, agent: &AgentId, now: Timestamp) -> Option<Timestamp> {
        let sessions = self.sessions.iter();
        let sessions = sessions.filter(|session| session.agent.agent == *agent);
        let limits = sessions.filter_map(|session| session.limited_until);
        limits.filter(|until| *until > now).max()
    }

    /// Whether an agent [keeps failing](Session::keeps_failing) somebody who takes part in a
    /// mission, and nobody there has done anything well with it since.
    pub fn keeps_failing(&self, agent: &AgentId, mission: &Mission) -> bool {
        let last = |which: fn(&Session) -> bool| {
            let members = mission.members.iter();
            let sessions = members.filter_map(|member| self.session(member.session));
            let sessions = sessions.filter(|it| it.agent.agent == *agent && which(it));
            sessions.filter_map(|session| session.finished).max()
        };
        last(Session::keeps_failing) > last(|it| it.verdict == Some(Verdict::Succeeded))
    }

    /// The tokens that each agent has used on a day, in an order that stays the same. Those that
    /// have used none are not there.
    pub fn used(&self, day: Date) -> Vec<(AgentId, u64)> {
        let mut used = BTreeMap::<&AgentId, u64>::new();
        for session in &self.sessions {
            *used.entry(&session.agent.agent).or_default() += session.spent.on(day);
        }
        let used = used.into_iter().filter(|(_, tokens)| *tokens > 0);
        used.map(|(agent, tokens)| (agent.clone(), tokens))
            .collect()
    }

    /// What goes on by itself, now or later.
    pub fn under_way(&self, now: Timestamp) -> UnderWay<'_> {
        let those = |which: &dyn Fn(&Session) -> bool| -> Vec<_> {
            let sessions = self.sessions.iter();
            sessions
                .filter(|session| !session.archived && which(session))
                .collect()
        };
        let automations = self.automations.iter();
        UnderWay {
            at_work: those(&|session| session.state.is_running()),
            waiting: those(&|session| session.state.waits_until(now).is_some()),
            planned: automations
                .filter(|it| it.may_run() && !self.is_paused(it.space))
                .collect(),
        }
    }

    /// What the user is needed for beside what a single session or item says.
    fn other_needs(&self, scope: Scope) -> Vec<Need<'_>> {
        let mut held = HashSet::new();
        let mut unconfirmed = Vec::<(Party, Vec<&Message>)>::new();
        for message in self.messages.iter() {
            match message.delivery {
                Delivery::Waiting => drop(held.insert(message.chain)),
                Delivery::Unconfirmed => {
                    match unconfirmed.iter_mut().find(|(to, _)| *to == message.to) {
                        Some((_, messages)) => messages.push(message),
                        None => unconfirmed.push((message.to, vec![message])),
                    }
                }
                _ => {}
            }
        }
        let chains = self.chains.iter().filter(|chain| held.contains(&chain.id));
        let chains = chains.filter_map(|chain| {
            let limit = chain.paused()?;
            Some(Need::Chain { chain, limit })
        });
        let missions = self.missions.iter().filter_map(|mission| {
            let why = mission.standstill()?;
            Some(Need::Mission { mission, why })
        });
        let unconfirmed = unconfirmed.into_iter();
        let unconfirmed = unconfirmed.map(|(to, messages)| Need::Unconfirmed { to, messages });
        let cut_off = self.sessions.iter().filter(|session| {
            !session.archived && self.is_cut_off(session) && scope.includes_session(session, self)
        });
        let cut_off: Vec<_> = cut_off.collect();
        let cut_off = (!cut_off.is_empty()).then_some(Need::CutOff(cut_off));
        let pages = self
            .sessions
            .iter()
            .filter(|session| !session.archived)
            .flat_map(|session| {
                let requests = session.page_requests.open().iter();
                requests.map(move |request| Need::Page { session, request })
            });
        let proposals = self
            .proposals
            .iter()
            .filter(|proposal| self.session(proposal.session).is_none_or(|s| !s.archived))
            .map(Need::Proposal);
        let needs = chains.chain(missions).chain(proposals).chain(unconfirmed);
        let needs = needs.chain(cut_off).chain(pages);
        needs.filter(|need| need.is_in(scope, self)).collect()
    }

    /// Whether a worker, or a bot that leads a mission, waits for the user to let it go on. What
    /// belongs to a paused bot goes on with it.
    fn is_cut_off(&self, session: &Session) -> bool {
        if session.archived {
            return false;
        }
        let leads = self
            .mission_led_from(session)
            .is_some_and(Mission::is_at_work);
        let is_cut_off = match session.role {
            Role::Home(_) | Role::Run { .. } if leads => {
                session.state == SessionState::Stopped { interrupted: true }
            }
            _ => session.is_cut_off(),
        };
        is_cut_off && session.space().is_some_and(|space| !self.is_paused(space))
    }

    /// What goes on with everyone, or with one bot in all of its spaces. A bot's overview leaves
    /// its Homes out while they work, because the user finds them at the bot.
    pub fn overview(&self, bot: Option<BotId>, now: Timestamp) -> Overview<'_> {
        self.survey(bot.map_or(Scope::Everyone, Scope::Bot), now)
    }

    /// Like the overview of a bot, for one of its spaces.
    pub fn overview_in(&self, space: Space, now: Timestamp) -> Overview<'_> {
        self.survey(Scope::Space(space), now)
    }

    /// Like the overview of a space, strictly scoped to one session's isolated line of work.
    pub fn overview_for_session(&self, session: SessionId, now: Timestamp) -> Overview<'_> {
        self.survey(Scope::Session(session), now)
    }

    fn survey(&self, scope: Scope, now: Timestamp) -> Overview<'_> {
        let is_stuck =
            |session: &Session| session.state.needs_user(now) && !self.is_failed_run(session);
        let needs_user = |session: &Session| {
            is_stuck(session) || session.is_undecided() || self.is_cut_off(session)
        };
        let is_asked_about = |item: ItemId| {
            let item = self.item(item);
            item.is_some_and(|item| matches!(item.state(), ItemState::NeedsYou(_)))
        };
        let waits = |session: &Session| session.state.waits_until(now).is_some();
        let mut workers = HashMap::<ItemId, Vec<&Session>>::new();
        for session in self.sessions.iter().filter(|session| !session.archived) {
            if let Some(item) = session.item() {
                workers.entry(item).or_default().push(session);
            }
        }

        let mut overview = Overview::default();
        let mut listed = HashSet::new();
        for item in self.items.iter().filter(|item| match scope {
            Scope::Session(sid) => self.item_belongs_to_session(item, sid),
            _ => scope.has(Some(item.owner)),
        }) {
            let mut list = match item.state() {
                ItemState::NeedsYou(decision) => {
                    overview.needs_you.push(Need::Decision { item, decision });
                    continue;
                }
                ItemState::Done | ItemState::Canceled => {
                    overview.closed.push(item);
                    continue;
                }
                ItemState::InProgress => &mut overview.in_progress,
                ItemState::Waiting { .. } => &mut overview.waiting,
                ItemState::Planned => &mut overview.planned,
            };
            let all = workers.remove(&item.id).unwrap_or_default();
            let those = |which: &dyn Fn(&Session) -> bool| -> Vec<_> {
                all.iter().copied().filter(|worker| which(worker)).collect()
            };
            let mut shown = those(&|worker| worker.state.is_running() && !needs_user(worker));
            if shown.is_empty() {
                if all.iter().any(|worker| needs_user(worker)) {
                    continue;
                }
                shown = those(&waits);
                if shown.is_empty() {
                    shown.extend(all.last());
                } else {
                    list = &mut overview.waiting;
                }
            }
            listed.extend(shown.iter().map(|worker| worker.id));
            list.push(Work::Item {
                item,
                workers: shown,
            });
        }

        for session in self.sessions.iter().filter(|session| {
            !session.archived && scope.includes_session(session, self) && !self.is_cut_off(session)
        }) {
            let is_home = matches!(session.role, Role::Home(_));
            let is_at_bot = is_home && !matches!(scope, Scope::Everyone);
            let has_its_place = listed.contains(&session.id) || is_at_bot;
            if is_stuck(session) {
                overview.needs_you.push(Need::Session(session));
            } else if let Some(landing) = &session.landing
                && landing.state == LandingState::Undecided
            {
                if !session.item().is_some_and(is_asked_about) {
                    let worker = session;
                    overview.needs_you.push(Need::Changes { worker, landing });
                }
            } else if session.state.is_running() {
                if !has_its_place {
                    overview.in_progress.push(Work::Session(session));
                }
            } else if waits(session) {
                if !has_its_place {
                    overview.waiting.push(Work::Session(session));
                }
            } else if !is_home && session.item().is_none() && self.mission_of(session.id).is_none()
            {
                overview.quiet.push(session);
            }
        }

        let automations = self.automations.iter();
        let failing = automations
            .filter(|automation| match scope {
                Scope::Session(sid) => {
                    automation.run.as_ref().and_then(|run| run.session()) == Some(sid)
                        || self
                            .home(automation.space)
                            .is_some_and(|home| home.id == sid)
                }
                _ => scope.has(Some(automation.space)),
            })
            .filter_map(|automation| {
                let setback = automation.complaint()?;
                Some(Need::Automation {
                    automation,
                    setback,
                })
            });
        overview.needs_you.extend(failing);

        overview.needs_you.extend(self.other_needs(scope));
        overview.needs_you.sort_by_key(Need::since);
        for list in [
            &mut overview.in_progress,
            &mut overview.waiting,
            &mut overview.planned,
        ] {
            list.sort_by_key(|work| Reverse(work.since()));
        }
        overview
            .quiet
            .sort_by_key(|session| Reverse(session.stirred()));
        overview.closed.sort_by_key(|item| Reverse(item.since()));
        overview
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AgentChoice, Dialog, Failure, Kind, Limits, MessageId, PageId, Party, PermissionMode,
        Permit, Plan, Planner, Portrait, RunIn, Schedule, Signal, Usage, Verdict, Wake, Watch,
        Wish,
    };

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
            name: format!("Bot {n}"),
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

    fn space(bot: u128) -> Space {
        Space::without_project(id(bot))
    }

    fn space_in(project: u128, bot: u128) -> Space {
        Space {
            project: Some(id(project)),
            ..space(bot)
        }
    }

    /// A session that came into its state at the minute that is also its id.
    fn session(n: u128, role: Role, state: SessionState) -> Session {
        Session {
            state,
            ..Session::new(id(n), role, agent(), at(n as i64))
        }
    }

    fn worker(n: u128, bot: u128, item: Option<u128>, state: SessionState) -> Session {
        let role = Role::Worker {
            space: space(bot),
            item: item.map(id),
            parent: None,
        };
        session(n, role, state)
    }

    /// An item in progress since the minute that is also its id.
    fn item(n: u128, owner: u128) -> Item {
        let mut item = Item::new(
            id(n),
            n as u32,
            String::new(),
            String::new(),
            space(owner),
            at(0),
        );
        item.proceed(at(n as i64)).unwrap();
        item
    }

    fn decision() -> Decision {
        Decision {
            question: "Merge now?".into(),
            ..Decision::default()
        }
    }

    fn asking() -> SessionState {
        SessionState::Asking(Dialog::Approval)
    }

    fn failed() -> SessionState {
        SessionState::Idle(Some(Outcome::Failed {
            reason: "429".into(),
            retry_at: None,
        }))
    }

    /// Has reached a limit that ends at minute 60. The tests look at minute 50.
    fn limited() -> SessionState {
        SessionState::Idle(Some(Outcome::Failed {
            reason: "Usage limit reached".into(),
            retry_at: Some(at(60)),
        }))
    }

    /// What is listed, by id: items as they are, sessions as negative numbers.
    #[derive(Debug, Default, PartialEq)]
    struct Listed {
        needs_you: Vec<i128>,
        in_progress: Vec<(i128, Vec<i128>)>,
        waiting: Vec<(i128, Vec<i128>)>,
        planned: Vec<(i128, Vec<i128>)>,
        quiet: Vec<i128>,
        closed: Vec<i128>,
    }

    fn listed(workbench: &Workbench, bot: Option<u128>) -> Listed {
        fn item(item: &Item) -> i128 {
            Uuid::from(item.id).as_u128() as i128
        }
        fn session(session: &Session) -> i128 {
            -(Uuid::from(session.id).as_u128() as i128)
        }
        fn works(works: Vec<Work>) -> Vec<(i128, Vec<i128>)> {
            let ids = |work| match work {
                Work::Item { item: i, workers } => {
                    (item(i), workers.into_iter().map(session).collect())
                }
                Work::Session(s) => (session(s), Vec::new()),
            };
            works.into_iter().map(ids).collect()
        }
        let overview = workbench.overview(bot.map(id), at(50));
        Listed {
            needs_you: overview
                .needs_you
                .iter()
                .map(|need| match need {
                    Need::Decision { item: i, .. } => item(i),
                    Need::Changes { worker, .. } | Need::Session(worker) => session(worker),
                    Need::Automation { automation, .. } => {
                        1000 + Uuid::from(automation.id).as_u128() as i128
                    }
                    other => panic!("not expected here: {other:?}"),
                })
                .collect(),
            in_progress: works(overview.in_progress),
            waiting: works(overview.waiting),
            planned: works(overview.planned),
            quiet: overview.quiet.into_iter().map(session).collect(),
            closed: overview.closed.into_iter().map(item).collect(),
        }
    }

    #[test]
    fn what_was_used_today_is_counted_for_each_agent() {
        let today = "2026-05-02".parse().unwrap();
        let spends = |n, agent: &str, day: &str, tokens| {
            let mut session = session(n, Role::Direct, SessionState::Working);
            session.agent.agent = AgentId(agent.into());
            let usage = Usage {
                input: tokens,
                cached: 1_000,
                output: 1,
            };
            session.spent.add(day.parse().unwrap(), &usage);
            session
        };
        let workbench = Workbench {
            sessions: vec![
                spends(1, "pi", "2026-05-02", 10),
                spends(2, "codex", "2026-05-02", 20),
                spends(3, "pi", "2026-05-02", 30),
                spends(4, "claude", "2026-05-01", 40),
            ],
            ..Default::default()
        };
        let used = [("codex", 21), ("pi", 42)];
        let used = used.map(|(agent, tokens)| (AgentId(agent.into()), tokens));
        assert_eq!(workbench.used(today), used);
    }

    #[test]
    fn only_what_goes_on_without_the_user_is_under_way() {
        let automation = |n: u128, bot: u128, wake: Wake| {
            let plan = Plan {
                name: String::new(),
                wake,
                instructions: String::new(),
                run_in: Default::default(),
                precheck: None,
            };
            Automation::new(id(n), space(bot), plan, Planner::User, at(40))
        };
        let at_times = |schedule| Wake::At {
            schedule,
            grace: Default::default(),
        };
        let hourly = || at_times(Schedule::Every { minutes: 60 });
        let mut paused = automation(20, 1, hourly());
        paused.pause(true, at(40));
        let over = automation(21, 1, at_times(Schedule::Once(at(30))));
        let of_a_resting_bot = automation(22, 2, hourly());
        let resting = Bot {
            paused: true,
            ..bot(2)
        };
        let stopped = SessionState::Stopped { interrupted: true };
        let mut workbench = Workbench {
            bots: vec![bot(1), resting],
            sessions: vec![
                session(10, Role::Direct, SessionState::Idle(None)),
                session(11, Role::Direct, stopped),
                session(12, Role::Direct, failed()),
            ],
            automations: vec![paused, over, of_a_resting_bot],
            ..Default::default()
        };
        assert!(workbench.under_way(at(50)).is_nothing());

        for (n, state) in [
            (13, SessionState::Working),
            (14, asking()),
            (15, SessionState::Starting),
            (16, SessionState::Unknown),
            (17, limited()),
        ] {
            workbench.sessions.push(session(n, Role::Direct, state));
        }
        let watch = Watch {
            project: id(1),
            events: Default::default(),
            label: None,
            number: None,
        };
        workbench.automations.extend([
            automation(23, 1, hourly()),
            automation(24, 1, at_times(Schedule::Once(at(60)))),
            automation(25, 1, Wake::On(watch)),
        ]);
        let under_way = workbench.under_way(at(50));
        let ids = |sessions: Vec<&Session>| -> Vec<_> {
            sessions
                .iter()
                .map(|it| Uuid::from(it.id).as_u128())
                .collect()
        };
        let planned: Vec<_> = under_way.planned.iter().map(|it| it.id).collect();
        assert_eq!(ids(under_way.at_work), [13, 14, 15, 16]);
        assert_eq!(ids(under_way.waiting), [17]);
        assert_eq!(planned, [id(23), id(24), id(25)]);
    }

    #[test]
    fn decisions_dialogs_and_failures_need_the_user_and_the_oldest_comes_first() {
        let mut merge = item(1, 1);
        merge.ask(decision(), at(30)).unwrap();
        let workbench = Workbench {
            items: vec![merge],
            sessions: vec![
                session(20, Role::Home(space(1)), asking()),
                session(10, Role::Direct, failed()),
            ],
            ..Default::default()
        };
        let expected = Listed {
            needs_you: vec![-10, -20, 1],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);
    }

    #[test]
    fn items_are_listed_by_their_state_and_the_newest_comes_first() {
        let mut planned = item(1, 1);
        planned = Item::new(planned.id, 1, String::new(), String::new(), space(1), at(1));
        let mut waiting = item(2, 1);
        waiting.wait("CI".into(), at(2)).unwrap();
        let mut done = item(3, 1);
        done.finish(0, at(8)).unwrap();
        let mut canceled = item(4, 1);
        canceled.cancel(0, at(9)).unwrap();
        let workbench = Workbench {
            items: vec![planned, waiting, done, canceled, item(5, 1), item(6, 1)],
            ..Default::default()
        };
        let expected = Listed {
            in_progress: vec![(6, vec![]), (5, vec![])],
            waiting: vec![(2, vec![])],
            planned: vec![(1, vec![])],
            closed: vec![4, 3],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);
    }

    #[test]
    fn an_item_comes_with_its_running_workers_or_else_with_the_last_one() {
        let done = SessionState::Idle(Some(Outcome::Completed));
        let workbench = Workbench {
            items: vec![item(1, 1), item(2, 1)],
            sessions: vec![
                worker(11, 1, Some(1), SessionState::Working),
                worker(12, 1, Some(1), done.clone()),
                worker(13, 1, Some(1), SessionState::Unknown),
                worker(21, 1, Some(2), done.clone()),
                worker(22, 1, Some(2), SessionState::Stopped { interrupted: true }),
            ],
            ..Default::default()
        };
        let expected = Listed {
            in_progress: vec![(2, vec![-22]), (1, vec![-11, -13])],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);
    }

    #[test]
    fn an_item_is_not_repeated_while_all_that_goes_on_with_it_needs_the_user() {
        let mut workbench = Workbench {
            items: vec![item(1, 1)],
            sessions: vec![worker(11, 1, Some(1), asking())],
            ..Default::default()
        };
        let mut expected = Listed {
            needs_you: vec![-11],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);

        let second = worker(12, 1, Some(1), SessionState::Working);
        workbench.sessions.push(second);
        expected.in_progress = vec![(1, vec![-12])];
        assert_eq!(listed(&workbench, None), expected);
    }

    /// A worker whose job is over since minute 40, with what became of its changes.
    fn landed(n: u128, item: u128, state: LandingState) -> Session {
        let stopped = SessionState::Stopped { interrupted: false };
        Session {
            verdict: Some(crate::Verdict::Succeeded),
            landing: Some(Landing {
                state,
                ..Landing::new(crate::Extent::default(), at(40))
            }),
            ..worker(n, 1, Some(item), stopped)
        }
    }

    #[test]
    fn changes_need_the_user_until_they_are_decided_on() {
        let mut workbench = Workbench {
            bots: vec![bot(1)],
            items: vec![item(1, 1)],
            sessions: vec![landed(11, 1, LandingState::Undecided)],
            ..Default::default()
        };
        let mut expected = Listed {
            needs_you: vec![-11],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);
        assert_eq!(workbench.presence(&bot(1), at(50)), Presence::NeedsYou);
        let overview = workbench.overview(None, at(50));
        let need = &overview.needs_you[0];
        assert!(matches!(need, Need::Changes { .. }));
        assert_eq!(need.since(), at(40));

        // The bot asks about the same item, and one card is enough for both.
        workbench.items[0].ask(decision(), at(45)).unwrap();
        expected.needs_you = vec![1];
        assert_eq!(listed(&workbench, None), expected);

        workbench.items = vec![item(1, 1)];
        expected.needs_you = Vec::new();
        expected.in_progress = vec![(1, vec![-11])];
        for state in [
            LandingState::WithBot,
            LandingState::Decided(crate::Fate::PutOff),
        ] {
            workbench.sessions = vec![landed(11, 1, state)];
            assert_eq!(listed(&workbench, None), expected);
            assert_eq!(workbench.presence(&bot(1), at(50)), Presence::Idle);
        }
    }

    #[test]
    fn what_has_reached_a_limit_with_a_known_end_is_waiting() {
        let mut workbench = Workbench {
            items: vec![item(1, 1)],
            sessions: vec![
                worker(11, 1, Some(1), limited()),
                session(12, Role::Direct, limited()),
                session(13, Role::Home(space(1)), limited()),
            ],
            ..Default::default()
        };
        let mut expected = Listed {
            waiting: vec![(-13, vec![]), (-12, vec![]), (1, vec![-11])],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);

        let second = worker(14, 1, Some(1), SessionState::Working);
        workbench.sessions.push(second);
        expected.in_progress = vec![(1, vec![-14])];
        expected.waiting = vec![(-13, vec![]), (-12, vec![]), (-11, vec![])];
        assert_eq!(listed(&workbench, None), expected);
    }

    #[test]
    fn a_worker_still_running_is_listed_by_itself_while_its_item_needs_the_user() {
        let mut merge = item(1, 1);
        merge.ask(decision(), at(1)).unwrap();
        let workbench = Workbench {
            items: vec![merge],
            sessions: vec![worker(11, 1, Some(1), SessionState::Working)],
            ..Default::default()
        };
        let expected = Listed {
            needs_you: vec![1],
            in_progress: vec![(-11, vec![])],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);
    }

    #[test]
    fn sessions_without_an_item_are_in_progress_or_quiet() {
        let workbench = Workbench {
            sessions: vec![
                session(1, Role::Direct, SessionState::Working),
                session(2, Role::Direct, SessionState::Idle(None)),
                worker(3, 1, None, SessionState::Stopped { interrupted: false }),
                session(4, Role::Home(space(1)), SessionState::Unknown),
                session(5, Role::Home(space(2)), SessionState::Idle(None)),
            ],
            ..Default::default()
        };
        let expected = Listed {
            in_progress: vec![(-4, vec![]), (-1, vec![])],
            quiet: vec![-3, -2],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);
    }

    #[test]
    fn the_overview_of_a_bot_holds_only_what_concerns_it_and_not_its_home() {
        let workbench = Workbench {
            items: vec![item(1, 1), item(2, 2)],
            sessions: vec![
                session(3, Role::Home(space(1)), SessionState::Working),
                session(4, Role::Home(space(2)), asking()),
                session(5, Role::Direct, SessionState::Working),
                // The first bot's worker, on an item that now belongs to the second.
                worker(6, 1, Some(2), SessionState::Working),
            ],
            ..Default::default()
        };
        let first = Listed {
            in_progress: vec![(-6, vec![]), (1, vec![])],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, Some(1)), first);
        let second = Listed {
            needs_you: vec![-4],
            in_progress: vec![(2, vec![-6])],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, Some(2)), second);
    }

    fn message(n: u64, chain: u128, from: u128, to: u128, delivery: Delivery) -> Message {
        Message {
            id: MessageId(n),
            chain: id(chain),
            hop: 0,
            from: Party::Bot(space(from)),
            to: Party::Bot(space(to)),
            kind: Kind::Question,
            text: String::new(),
            item: None,
            sent_at: at(n as i64),
            delivery,
        }
    }

    /// A chain that came to its limit of turns at this minute.
    fn paused_chain(n: u128, minute: i64) -> Chain {
        let mut chain = Chain::new(id(n));
        let limits = Limits {
            turns: Some(0),
            ..Limits::default()
        };
        chain.begin_turn(0, &limits, at(minute));
        chain
    }

    /// The needs of everyone and of the bots 1 to 3, and whether the presence of those three says so.
    fn needs(workbench: &Workbench) -> [Vec<Need<'_>>; 4] {
        let overview = |bot: Option<u128>| workbench.overview(bot.map(id), at(50)).needs_you;
        for bot in &workbench.bots {
            let needs_you = !workbench
                .overview(Some(bot.id), at(50))
                .needs_you
                .is_empty();
            let presence = workbench.presence(bot, at(50));
            assert_eq!(presence == Presence::NeedsYou, needs_you, "{}", bot.name);
        }
        [None, Some(1), Some(2), Some(3)].map(overview)
    }

    #[test]
    fn a_chain_at_its_limit_needs_the_user_while_something_waits_in_it() {
        let workbench = Workbench {
            bots: vec![bot(1), bot(2), bot(3)],
            chains: vec![paused_chain(1, 9), paused_chain(2, 8), Chain::new(id(3))].into(),
            messages: vec![
                message(1, 1, 1, 2, Delivery::Delivered),
                message(2, 1, 2, 1, Delivery::Waiting),
                message(3, 2, 3, 1, Delivery::Canceled),
                message(4, 3, 3, 1, Delivery::Waiting),
            ]
            .into(),
            ..Default::default()
        };
        let need = || {
            vec![Need::Chain {
                chain: &workbench.chains[0],
                limit: Limit::Turns,
            }]
        };
        assert_eq!(needs(&workbench), [need(), need(), need(), vec![]]);
        assert_eq!(need()[0].since(), at(9));
    }

    #[test]
    fn unconfirmed_messages_are_one_need_for_each_receiver() {
        let workbench = Workbench {
            bots: vec![bot(1), bot(2), bot(3)],
            messages: vec![
                message(4, 1, 1, 2, Delivery::Unconfirmed),
                message(5, 1, 2, 3, Delivery::Unconfirmed),
                message(6, 2, 3, 2, Delivery::Unconfirmed),
            ]
            .into(),
            ..Default::default()
        };
        let all = &workbench.messages;
        let need = |to: u128, which: &[usize]| Need::Unconfirmed {
            to: Party::Bot(space(to)),
            messages: which.iter().map(|nth| &all[*nth]).collect(),
        };
        let (second, third) = (need(2, &[0, 2]), need(3, &[1]));
        let expected = [
            vec![second.clone(), third.clone()],
            vec![],
            vec![second],
            vec![third],
        ];
        assert_eq!(needs(&workbench), expected);
    }

    #[test]
    fn what_an_agent_asks_for_in_the_browser_is_a_need_of_its_own() {
        let nas = Permit::Host { host: "nas".into() };
        let private = Wish::Permit(nas.clone());
        let login = Wish::Page {
            page: PageId(3),
            reason: Some("Sign in, please.".into()),
        };
        let mut home = session(1, Role::Home(space(1)), SessionState::Working);
        home.page_requests.ask(private.clone(), at(5));
        home.page_requests.ask(login.clone(), at(6));
        let mut workbench = Workbench {
            bots: vec![bot(1), bot(2)],
            sessions: vec![home],
            ..Workbench::default()
        };
        let asked = |workbench: &Workbench, bot| {
            let needs = workbench.overview(bot, at(9)).needs_you;
            let asked = needs.iter().map(|need| match need {
                Need::Page { request, .. } => (request.wish.clone(), request.since),
                other => panic!("{other:?}"),
            });
            asked.collect::<Vec<_>>()
        };
        let both = vec![(private.clone(), at(5)), (login.clone(), at(6))];
        assert_eq!(asked(&workbench, None), both);
        assert_eq!(asked(&workbench, Some(id(1))), both);
        assert_eq!(asked(&workbench, Some(id(2))), []);
        assert_eq!(workbench.presence(&bot(1), at(9)), Presence::NeedsYou);

        workbench.sessions[0].page_requests.decide(&nas, true);
        assert_eq!(asked(&workbench, None), [(login, at(6))]);
    }

    #[test]
    fn workers_that_were_cut_off_are_one_need_and_their_items_are_not_repeated() {
        let cut_off = || SessionState::Stopped { interrupted: true };
        let mut done = worker(14, 1, None, cut_off());
        done.verdict = Some(Verdict::Failed);
        let mut paused = bot(3);
        paused.paused = true;
        let workbench = Workbench {
            bots: vec![bot(1), bot(2), paused],
            items: vec![item(1, 1)],
            sessions: vec![
                worker(11, 1, Some(1), cut_off()),
                worker(12, 2, None, cut_off()),
                // It goes on together with its bot.
                worker(13, 3, None, cut_off()),
                done,
                session(15, Role::Home(space(1)), cut_off()),
            ],
            ..Default::default()
        };
        let need = |which: &[usize]| {
            let workers = which.iter().map(|nth| &workbench.sessions[*nth]);
            vec![Need::CutOff(workers.collect())]
        };
        let expected = [need(&[0, 1]), need(&[0]), need(&[1]), vec![]];
        assert_eq!(needs(&workbench), expected);
        assert_eq!(need(&[1, 0])[0].since(), at(11));
        assert!(workbench.overview(None, at(50)).in_progress.is_empty());
    }

    #[test]
    fn the_presence_of_a_bot_shows_the_most_urgent_of_its_sessions_and_items() {
        let mut workbench = Workbench {
            bots: vec![bot(1)],
            ..Default::default()
        };
        let presence = |workbench: &Workbench| workbench.presence(&workbench.bots[0], at(50));
        assert_eq!(presence(&workbench), Presence::Idle);
        for (state, expected) in [
            (SessionState::Stopped { interrupted: false }, Presence::Idle),
            (limited(), Presence::Waiting),
            (SessionState::Unknown, Presence::Unknown),
            (SessionState::Working, Presence::Working),
            (failed(), Presence::Failed),
            (asking(), Presence::NeedsYou),
        ] {
            let n = 10 + workbench.sessions.len() as u128;
            workbench.sessions.push(worker(n, 1, None, state.clone()));
            assert_eq!(presence(&workbench), expected, "{state:?}");
        }

        workbench.sessions.clear();
        let mut merge = item(1, 1);
        merge.ask(decision(), at(1)).unwrap();
        workbench.items.push(merge);
        assert_eq!(presence(&workbench), Presence::NeedsYou);
        workbench.items[0].owner = space(2);
        assert_eq!(presence(&workbench), Presence::Idle);

        workbench.bots[0].paused = true;
        assert_eq!(presence(&workbench), Presence::Paused);
    }

    #[test]
    fn an_automation_that_keeps_failing_is_told_of_once() {
        let role = Role::Run {
            space: space(1),
            automation: id(7),
        };
        let plan = Plan {
            name: "Digest".into(),
            wake: Wake::At {
                schedule: Schedule::Every { minutes: 5 },
                grace: Default::default(),
            },
            instructions: "Sum up the day.".into(),
            run_in: RunIn::NewSession,
            precheck: None,
        };
        let mut digest = Automation::new(id(7), space(1), plan, Planner::User, at(0));
        for minute in [10, 20] {
            digest.fail(Failure::Turn("500".into()), None, at(minute));
        }
        let mut workbench = Workbench {
            bots: vec![bot(1)],
            sessions: vec![session(10, role, failed()), session(20, role, failed())],
            automations: vec![digest],
            ..Default::default()
        };
        let mut expected = Listed {
            needs_you: vec![1007],
            quiet: vec![-20, -10],
            ..Default::default()
        };
        assert_eq!(listed(&workbench, None), expected);
        assert_eq!(listed(&workbench, Some(1)), expected);
        assert_eq!(listed(&workbench, Some(2)), Listed::default());
        assert_eq!(
            workbench.presence(&workbench.bots[0], at(50)),
            Presence::Failed
        );
        let since = workbench.overview(None, at(50)).needs_you[0].since();
        assert_eq!(since, at(10));

        // What an agent asks in the middle of a run only the user can answer.
        workbench.sessions[1].state = asking();
        expected.needs_you = vec![1007, -20];
        expected.quiet = vec![-10];
        assert_eq!(listed(&workbench, None), expected);

        // Once it succeeds, the failures of the past need nobody.
        workbench.automations[0].setback = None;
        workbench.sessions[1].state = SessionState::Idle(Some(Outcome::Completed));
        expected.needs_you = vec![];
        expected.quiet = vec![-20, -10];
        assert_eq!(listed(&workbench, None), expected);
        assert_eq!(
            workbench.presence(&workbench.bots[0], at(50)),
            Presence::Idle
        );
    }

    #[test]
    fn an_item_is_followed_at_its_running_worker_its_last_one_or_its_owners_home() {
        let mut workbench = Workbench {
            items: vec![item(1, 1)],
            ..Default::default()
        };
        let followed = |workbench: &Workbench| {
            let session = workbench.session_of(&workbench.items[0]);
            session.map(|session| Uuid::from(session.id).as_u128())
        };
        assert_eq!(followed(&workbench), None);
        let idle = SessionState::Idle(None);
        for (session, expected) in [
            (session(1, Role::Home(space(1)), SessionState::Working), 1),
            (worker(2, 1, Some(1), idle.clone()), 2),
            (worker(3, 1, Some(1), SessionState::Working), 3),
            (worker(4, 1, Some(1), idle), 3),
            (worker(5, 1, Some(1), SessionState::Unknown), 5),
        ] {
            workbench.sessions.push(session);
            assert_eq!(followed(&workbench), Some(expected));
        }
    }

    #[test]
    fn a_message_is_found_by_its_id() {
        let message = |n| message(n, 1, 1, 2, Delivery::Delivered);
        let workbench = Workbench {
            messages: Vec::from([2, 5, 9].map(message)).into(),
            ..Default::default()
        };
        assert_eq!(workbench.message(MessageId(5)), Some(&message(5)));
        assert_eq!(workbench.message(MessageId(6)), None);
    }

    #[test]
    fn what_goes_on_in_one_space_is_not_seen_from_another() {
        let mut merge = item(1, 1);
        merge.owner = space_in(7, 1);
        merge.ask(decision(), at(30)).unwrap();
        let mut builds = worker(12, 1, None, SessionState::Working);
        builds.role = Role::Worker {
            space: space_in(8, 1),
            item: None,
            parent: None,
        };
        let done = || SessionState::Idle(None);
        let mut workbench = Workbench {
            bots: vec![bot(1), bot(2)],
            items: vec![merge],
            sessions: vec![
                session(10, Role::Home(space_in(7, 1)), done()),
                session(11, Role::Home(space_in(8, 1)), done()),
                session(13, Role::Home(space_in(7, 2)), done()),
                builds,
            ],
            ..Default::default()
        };
        let own = [space(1), space_in(7, 1), space_in(8, 1)];
        assert_eq!(workbench.spaces_of(id(1)).collect::<Vec<_>>(), own);
        let spaces_exist = [space(2), space_in(7, 2), space_in(8, 2), space(3)];
        let spaces_exist = spaces_exist.map(|space| workbench.has_space(space));
        assert_eq!(spaces_exist, [true, true, false, false]);

        let presence = |workbench: &Workbench| own.map(|it| workbench.presence_in(it, at(50)));
        let [idle, needs_you, working] = [Presence::Idle, Presence::NeedsYou, Presence::Working];
        assert_eq!(presence(&workbench), [idle, needs_you, working]);
        assert_eq!(workbench.presence(&bot(1), at(50)), needs_you);
        let sees = |space| {
            let overview = workbench.overview_in(space, at(50));
            (overview.needs_you.len(), overview.in_progress.len())
        };
        assert_eq!(own.map(sees), [(0, 0), (1, 0), (0, 1)]);

        workbench.bots[0].paused_in = [Some(id(7))].into();
        assert_eq!(presence(&workbench), [idle, Presence::Paused, working]);
        assert_eq!(workbench.presence(&workbench.bots[0], at(50)), working);
        assert!(!workbench.is_paused(space_in(7, 2)));
        workbench.bots[0].paused = true;
        assert_eq!(presence(&workbench), [Presence::Paused; 3]);
    }

    #[test]
    fn what_would_be_lost_with_a_project_is_counted_over_all_its_bots() {
        let mut open = item(1, 1);
        open.owner = space_in(7, 1);
        let mut over = item(2, 1);
        over.owner = space_in(7, 2);
        over.finish(0, at(3)).unwrap();
        let workbench = Workbench {
            items: vec![open, over, item(4, 1)],
            sessions: vec![
                session(10, Role::Home(space_in(7, 1)), SessionState::Working),
                session(11, Role::Home(space(1)), SessionState::Working),
                session(12, Role::Home(space_in(7, 2)), SessionState::Working),
                worker(13, 1, None, SessionState::Working),
                session(14, Role::Direct, SessionState::Working),
            ],
            ..Default::default()
        };
        let there: Vec<_> = workbench.spaces_in(id(7)).collect();
        assert_eq!(there, [space_in(7, 1), space_in(7, 2)]);
        let goes = Contents {
            sessions: 2,
            open_items: 1,
            ..Contents::default()
        };
        assert_eq!(workbench.contents_of(&there), goes);
        assert_eq!(workbench.contents_of(&[]), Contents::default());
    }

    #[test]
    fn mail_waits_at_the_home_of_a_bot_and_at_a_worker() {
        let message = |to, delivery| Message {
            to,
            delivery,
            ..message(1, 1, 9, 1, delivery)
        };
        let to_bot = Party::Bot(space(1));
        let workbench = Workbench {
            sessions: vec![
                session(1, Role::Home(space(1)), SessionState::Working),
                worker(2, 1, None, SessionState::Working),
                session(3, Role::Direct, SessionState::Working),
            ],
            messages: vec![
                message(to_bot, Delivery::Waiting),
                message(to_bot, Delivery::Waiting),
                message(to_bot, Delivery::Delivered),
                message(Party::Worker(id(2)), Delivery::Waiting),
            ]
            .into(),
            ..Default::default()
        };
        let waiting: Vec<_> = workbench
            .sessions
            .iter()
            .map(|session| workbench.waiting_mail(session))
            .collect();
        assert_eq!(waiting, [2, 1, 0]);
    }

    #[test]
    fn an_agent_is_at_its_limit_until_the_last_of_its_sessions_can_go_on() {
        let until = |n, minute| {
            let mut session = session(n, Role::Direct, SessionState::Working);
            let outcome = Outcome::Failed {
                reason: "429".into(),
                retry_at: Some(at(minute)),
            };
            session.hear(Signal::Ended(outcome), at(1));
            session
        };
        let mut gone = until(1, 60);
        gone.program_ended(at(2));
        let mut goes_on = until(3, 80);
        goes_on.hear(Signal::Ended(Outcome::Completed), at(2));
        let mut other = until(4, 90);
        other.agent.agent = AgentId("codex".into());
        let workbench = Workbench {
            sessions: vec![gone, until(2, 40), goes_on, other],
            ..Default::default()
        };
        let limited = |agent: &str, now| workbench.limited_until(&AgentId(agent.into()), at(now));
        assert_eq!(limited("pi", 10), Some(at(60)));
        assert_eq!(limited("pi", 60), None);
        assert_eq!(limited("codex", 60), Some(at(90)));
        assert_eq!(limited("claude", 10), None);
    }

    #[test]
    fn archived_sessions_are_hidden_from_active_views_while_preserving_history_and_spaces() {
        let today = "2026-05-02".parse().unwrap();
        let usage = Usage {
            input: 40,
            cached: 0,
            output: 10,
        };
        let pic = PictureId::from(Uuid::from_u128(99));
        let in_project = space_in(7, 1);

        let mut archived_home = session(10, Role::Home(in_project), asking());
        archived_home.archived = true;
        archived_home.portrait = Some(Portrait::Own {
            picture: pic,
            tones: crate::Character::Animal(crate::Animal::Owl),
        });
        archived_home.spent.add(today, &usage);
        archived_home.page_requests.ask(
            Wish::Page {
                page: PageId(1),
                reason: None,
            },
            at(10),
        );

        let mut archived_worker =
            worker(11, 1, Some(1), SessionState::Stopped { interrupted: true });
        archived_worker.role = Role::Worker {
            space: in_project,
            item: Some(id(1)),
            parent: None,
        };
        archived_worker.archived = true;
        archived_worker.spent.add(today, &usage);

        let mut archived_undecided = landed(12, 1, LandingState::Undecided);
        archived_undecided.role = Role::Worker {
            space: in_project,
            item: Some(id(1)),
            parent: None,
        };
        archived_undecided.archived = true;

        let mut archived_direct = session(13, Role::Direct, SessionState::Working);
        archived_direct.archived = true;

        let mut archived_waiting = session(14, Role::Direct, limited());
        archived_waiting.archived = true;

        let mut item_in_project = item(1, 1);
        item_in_project.owner = in_project;

        let mut workbench = Workbench {
            bots: vec![bot(1)],
            items: vec![item_in_project],
            sessions: vec![
                archived_home,
                archived_worker,
                archived_undecided,
                archived_direct,
                archived_waiting,
            ],
            ..Default::default()
        };

        assert_eq!(workbench.home(in_project), None);
        assert!(workbench.session(id(10)).is_some());
        assert_eq!(workbench.used(today), vec![(AgentId("pi".into()), 100)]);
        assert!(workbench.pictures().any(|p| p == pic));
        assert_eq!(
            workbench.spaces_in(id(7)).collect::<Vec<_>>(),
            vec![in_project]
        );
        assert_eq!(
            workbench.spaces_of(id(1)).collect::<Vec<_>>(),
            vec![space(1), in_project]
        );
        assert!(workbench.has_space(in_project));
        assert!(workbench.under_way(at(50)).is_nothing());
        assert_eq!(workbench.presence_in(in_project, at(50)), Presence::Idle);
        assert_eq!(
            workbench.presence(&workbench.bots[0], at(50)),
            Presence::Idle
        );
        assert_eq!(workbench.session_of(&workbench.items[0]), None);

        let overview = workbench.overview(None, at(50));
        assert!(overview.needs_you.is_empty(), "{:?}", overview.needs_you);
        assert!(overview.waiting.is_empty(), "{:?}", overview.waiting);
        assert!(overview.quiet.is_empty(), "{:?}", overview.quiet);
        assert_eq!(listed(&workbench, None).in_progress, vec![(1, vec![])]);

        // Adding a fresh active Home in the same space makes `home` return it without duplicating spaces.
        workbench.sessions.push(session(
            15,
            Role::Home(in_project),
            SessionState::Idle(None),
        ));
        assert_eq!(workbench.home(in_project).map(|s| s.id), Some(id(15)));
        assert_eq!(
            workbench.spaces_in(id(7)).collect::<Vec<_>>(),
            vec![in_project]
        );
        assert_eq!(
            workbench.spaces_of(id(1)).collect::<Vec<_>>(),
            vec![space(1), in_project]
        );
        assert_eq!(
            workbench.session_of(&workbench.items[0]).map(|s| s.id),
            Some(id(15))
        );
    }

    #[test]
    fn project_sessions_archived_lists_roles_proposals_changes_and_manageability_follow_one_seam() {
        use crate::{
            Appointment, CommitId, Ending, Extent, Formation, Member, MissionLimits, Terms,
            Worktree,
        };

        let proj: ProjectId = id(7);
        let other_proj: ProjectId = id(8);
        let in_proj = space_in(7, 1);
        let in_other = space_in(8, 1);
        let worktree = Worktree {
            repository: "/work/shop/.git".into(),
            path: "/work/shop/wt".into(),
            folder: "/work/shop/wt".into(),
            branch: "mia/wt".into(),
            start: CommitId("abc".into()),
            target: Some("main".into()),
            left_out: 0,
        };

        let mut projectless_home = session(1, Role::Home(space(1)), SessionState::Working);
        projectless_home.project = Some(proj);

        let lead_home = session(2, Role::Home(in_proj), SessionState::Working);
        let mut active_direct = session(3, Role::Direct, SessionState::Idle(None));
        active_direct.project = Some(proj);
        active_direct.worktree = Some(worktree.clone());

        let mut archived_direct = session(
            4,
            Role::Direct,
            SessionState::Stopped { interrupted: false },
        );
        archived_direct.project = Some(proj);
        archived_direct.archived = true;
        archived_direct.worktree = Some(worktree.clone());

        let active_member = session(
            5,
            Role::Worker {
                space: in_proj,
                item: None,
                parent: Some(id(2)),
            },
            SessionState::Stopped { interrupted: false },
        );
        let mut replaced_member = session(
            6,
            Role::Worker {
                space: in_proj,
                item: None,
                parent: Some(id(2)),
            },
            SessionState::Stopped { interrupted: false },
        );
        replaced_member.archived = true;

        let mut finished_archived_member = session(
            7,
            Role::Worker {
                space: in_proj,
                item: None,
                parent: Some(id(2)),
            },
            SessionState::Stopped { interrupted: false },
        );
        finished_archived_member.archived = true;

        let mut landed_holder = session(
            8,
            Role::Worker {
                space: in_proj,
                item: None,
                parent: Some(id(2)),
            },
            SessionState::Idle(None),
        );
        landed_holder.landing = Some(Landing::new(Extent::default(), at(8)));
        landed_holder.worktree = Some(worktree.clone());

        let other_home = session(9, Role::Home(in_other), SessionState::Working);

        let terms = Terms {
            goal: id(1),
            formation: Formation::Orchestrator,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let portrait = Portrait::for_new_bot(None, &[]);
        let mut active_mission = Mission::new(
            id(100),
            in_proj,
            id(2),
            terms.clone(),
            worktree.clone(),
            at(10),
        );
        active_mission.members = vec![
            Member {
                session: id(6),
                duty: crate::Duty::Build,
                portrait,
                takes_over: None,
                appointment: Appointment::default(),
            },
            Member {
                session: id(5),
                duty: crate::Duty::Build,
                portrait,
                takes_over: Some(id(6)),
                appointment: Appointment::default(),
            },
        ];

        let mut ended_mission =
            Mission::new(id(101), in_proj, id(2), terms.clone(), worktree, at(5));
        ended_mission.members = vec![Member {
            session: id(7),
            duty: crate::Duty::Build,
            portrait,
            takes_over: None,
            appointment: Appointment::default(),
        }];
        ended_mission.end(Ending::Reached, at(9));
        ended_mission.landing = Some(id(8));

        let active_proposal = Proposal {
            id: id(200),
            space: in_proj,
            session: id(2),
            terms: terms.clone(),
            hurdle: None,
            since: at(12),
        };
        let archived_proposal = Proposal {
            id: id(201),
            space: in_proj,
            session: id(4),
            terms: terms.clone(),
            hurdle: None,
            since: at(13),
        };
        let other_proposal = Proposal {
            id: id(202),
            space: in_other,
            session: id(9),
            terms,
            hurdle: None,
            since: at(14),
        };

        let mut workbench = Workbench {
            bots: vec![bot(1)],
            sessions: vec![
                projectless_home,
                lead_home,
                active_direct,
                archived_direct,
                active_member,
                replaced_member,
                finished_archived_member,
                landed_holder,
                other_home,
            ],
            missions: vec![active_mission, ended_mission],
            proposals: vec![active_proposal, archived_proposal, other_proposal],
            ..Default::default()
        };

        let active_ids: Vec<_> = workbench
            .project_sessions(proj)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(active_ids, vec![id(2), id(3), id(5), id(8)]);

        let archived_ids: Vec<_> = workbench
            .archived_project_sessions(proj)
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(archived_ids, vec![id(4), id(7)]);

        let role_ids: Vec<_> = workbench
            .active_project_roles(proj, at(20))
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(role_ids, vec![id(2), id(5)]);

        let proposal_ids: Vec<_> = workbench.project_proposals(proj).map(|p| p.id).collect();
        assert_eq!(proposal_ids, vec![id(200)]);

        assert_eq!(
            workbench.changes_session_in(proj).map(|s| s.id),
            Some(id(8))
        );
        let saved = workbench.sessions[7].clone();
        workbench.sessions[7].landing = None;
        workbench.sessions[7].worktree = None;
        workbench.missions[1].landing = None;
        assert_eq!(
            workbench.changes_session_in(proj).map(|s| s.id),
            Some(id(3))
        );
        workbench.sessions[7] = saved;
        workbench.missions[1].landing = Some(id(8));

        // Manageability and deletion rules:
        assert!(!workbench.is_session_manageable(id(2))); // leads active mission
        assert!(!workbench.can_delete_session(id(2)));
        assert!(workbench.is_session_manageable(id(3))); // ordinary direct session
        assert!(workbench.can_delete_session(id(3)));
        assert!(!workbench.is_session_manageable(id(5))); // member of active mission
        assert!(workbench.can_delete_session(id(5))); // engine worker-deletion recovery contract
        assert!(workbench.is_session_manageable(id(7))); // member of ended mission
        assert!(workbench.can_delete_session(id(7)));
        assert!(!workbench.is_session_manageable(id(8))); // holds mission landing
        assert!(!workbench.can_delete_session(id(8)));
        assert!(!workbench.is_session_manageable(id(999)));
        assert!(!workbench.can_delete_session(id(999)));
        // Where nobody has a copy, there is still the project's own folder.
        let in_place = workbench.changes_session_in(other_proj);
        assert_eq!(in_place.map(|s| s.id), Some(id(9)));
        let nowhere = workbench.changes_session_in(id(999));
        assert_eq!(nowhere.map(|s| s.id), None);
    }

    #[test]
    fn sibling_homes_in_one_space_isolate_mail_missions_items_workers_and_manageability() {
        use crate::{CommitId, Formation, MissionLimits, Terms, Worktree};

        let proj: ProjectId = id(7);
        let untrusted_proj: ProjectId = id(8);
        let in_proj = space_in(7, 1);
        let in_untrusted = space_in(8, 1);
        let worktree = Worktree {
            repository: "/work/shop/.git".into(),
            path: "/work/shop/wt".into(),
            folder: "/work/shop/wt".into(),
            branch: "mia/wt".into(),
            start: CommitId("abc".into()),
            target: Some("main".into()),
            left_out: 0,
        };

        let home1 = session(10, Role::Home(in_proj), SessionState::Idle(None));
        let home2 = session(20, Role::Home(in_proj), SessionState::Idle(None));
        let home_untrusted = session(30, Role::Home(in_untrusted), SessionState::Idle(None));
        let direct = session(40, Role::Direct, SessionState::Idle(None));

        let w1 = session(
            11,
            Role::Worker {
                space: in_proj,
                item: Some(id(101)),
                parent: Some(id(10)),
            },
            SessionState::Working,
        );
        let w2 = session(
            21,
            Role::Worker {
                space: in_proj,
                item: Some(id(102)),
                parent: Some(id(20)),
            },
            SessionState::Working,
        );

        let mut i1 = item(101, 1);
        i1.owner = in_proj;
        i1.session = Some(id(10));
        let mut i2 = item(102, 1);
        i2.owner = in_proj;
        i2.session = Some(id(20));

        let teamwork_terms = Terms {
            goal: id(101),
            formation: Formation::Teamwork,
            limits: MissionLimits::default(),
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Default::default(),
            permission: None,
        };
        let teamwork = Mission::new(id(500), in_proj, id(10), teamwork_terms, worktree, at(1));

        let to_space = Message {
            id: MessageId(1),
            chain: id(1),
            hop: 0,
            from: Party::Bot(space_in(7, 2)),
            to: Party::Bot(in_proj),
            kind: Kind::Question,
            text: "for primary".into(),
            item: None,
            sent_at: at(1),
            delivery: Delivery::Waiting,
        };
        let to_home2 = Message {
            id: MessageId(2),
            chain: id(2),
            hop: 0,
            from: Party::Worker(id(21)),
            to: Party::Session(id(20)),
            kind: Kind::Report(crate::Verdict::Succeeded),
            text: "for line 2".into(),
            item: Some(id(102)),
            sent_at: at(2),
            delivery: Delivery::Waiting,
        };

        let workbench = Workbench {
            projects: vec![
                Project {
                    id: proj,
                    name: "shop".into(),
                    path: "/work/shop".into(),
                    trusted: true,
                    lasting_logins: false,
                    leftovers: Vec::new(),
                },
                Project {
                    id: untrusted_proj,
                    name: "raw".into(),
                    path: "/work/raw".into(),
                    trusted: false,
                    lasting_logins: false,
                    leftovers: Vec::new(),
                },
            ],
            bots: vec![bot(1)],
            sessions: vec![home1, home2, home_untrusted, direct, w1, w2],
            items: vec![i1, i2],
            missions: vec![teamwork],
            messages: vec![to_space, to_home2].into(),
            ..Default::default()
        };

        // Multiple Homes exist in one space; primary Home receives space mail, sibling gets only its own.
        let home_ids: Vec<_> = workbench.homes(in_proj).map(|s| s.id).collect();
        assert_eq!(home_ids, vec![id(10), id(20)]);
        assert_eq!(workbench.waiting_mail(&workbench.sessions[0]), 1);
        assert_eq!(workbench.waiting_mail(&workbench.sessions[1]), 1);
        assert!(workbench.receives(&workbench.sessions[0], Party::Bot(in_proj)));
        assert!(!workbench.receives(&workbench.sessions[1], Party::Bot(in_proj)));
        assert!(workbench.receives(&workbench.sessions[1], Party::Session(id(20))));

        // Mission host protection applies even to Teamwork (Leads::Member), without blocking sibling line!
        assert!(!workbench.can_delete_session(id(10)));
        assert!(!workbench.is_session_manageable(id(10)));
        assert!(workbench.can_delete_session(id(20)));
        assert!(workbench.is_session_manageable(id(20)));

        // Work mode eligibility follows one predicate.
        assert!(!workbench.can_start_mission(id(10))); // already hosts Teamwork mission
        assert!(workbench.can_start_mission(id(20))); // free Home in trusted project
        assert!(!workbench.can_start_mission(id(30))); // untrusted project
        assert!(!workbench.can_start_mission(id(40))); // Role::Direct

        // Workers & session-scoped overview stay strictly isolated between lines.
        let w_of_10: Vec<_> = workbench.workers_of_session(id(10)).map(|s| s.id).collect();
        let w_of_20: Vec<_> = workbench.workers_of_session(id(20)).map(|s| s.id).collect();
        assert_eq!(w_of_10, vec![id(11)]);
        assert_eq!(w_of_20, vec![id(21)]);

        let ov10 = workbench.overview_for_session(id(10), at(10));
        let ov20 = workbench.overview_for_session(id(20), at(10));
        assert_eq!(ov10.in_progress.len(), 1);
        assert_eq!(ov20.in_progress.len(), 1);
        assert!(matches!(&ov10.in_progress[0], Work::Item { item, .. } if item.id == id(101)));
        assert!(matches!(&ov20.in_progress[0], Work::Item { item, .. } if item.id == id(102)));
    }
}
