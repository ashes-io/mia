use std::{collections::BTreeMap, mem};

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    Appointment, Brief, CustomDuty, Duty, Formation, Gate, Hurdle, Item, ItemId, Leads, Manner,
    Message, MessageId, MissionId, NeedsApproval, PartError, Party, PermissionMode, Portrait, Role,
    ScriptError, Session, SessionId, Space, Team, Usage, Workbench, Workflow, Worktree,
};

/// So many leads in a row that are lost are a sign that the next one would be, too.
const LOST_LEADS: u32 = 2;

/// One goal at which several agents work, on a branch that belongs to them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mission {
    pub id: MissionId,
    /// Where the bot is that the user talks to about it.
    pub space: Space,
    /// The originating session that started and hosts this mission. `None` only for records stored
    /// before missions bound to a specific session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    pub terms: Terms,
    /// Its branch, where the work of the members comes together. The folder is there only while
    /// somebody looks at it.
    pub worktree: Worktree,
    /// Everybody who has ever taken part, the first one first.
    pub members: Vec<Member>,
    /// How far the script has come, if one leads.
    #[serde(default)]
    pub workflow: Option<Workflow>,
    state: MissionState,
    since: Timestamp,
    used: Used,
    /// Whoever leads was woken because everybody was silent, and nothing has come of it so far.
    is_roused: bool,
    /// What keeps mia from joining the work of its members, and since when.
    hurdle: Option<(Hurdle, Timestamp)>,
    /// How far everybody has read the [board](crate::Board).
    #[serde(default)]
    read: Vec<(Party, MessageId)>,
    /// What the member that led it last has to say to the next one.
    #[serde(default)]
    pub left_behind: String,
    /// How many of those that led it have gone one after the other without having come to an end.
    #[serde(default)]
    lost_leads: u32,
    /// The session through which what was joined on its branch waits to be landed, once it is over.
    #[serde(default)]
    pub landing: Option<SessionId>,
}

/// What a mission is to reach, how, and how far it may go before it asks the user.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Terms {
    /// The goal, and how one can tell that it is reached.
    pub goal: ItemId,
    pub formation: Formation,
    pub limits: MissionLimits,
    /// The duties that the user has added, as they were when it began.
    pub duties: Vec<CustomDuty>,
    /// Who does them. A copy, so that nothing changes for the mission when the user changes the
    /// team. `None` if they had set up none.
    pub team: Option<Team>,
    /// What the user has agreed to, if the formation needs one.
    pub brief: Option<Brief>,
    /// The same for a formation that a script leads.
    pub script: Option<String>,
    /// What the script is started with, if there is one.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub args: Map<String, Value>,
    /// What its members may do without asking, if the user has said so for this mission. Else as
    /// much as whoever has them work.
    #[serde(default)]
    pub permission: Option<PermissionMode>,
}

/// A worker that takes part in a mission. Its name is the title of its session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub session: SessionId,
    pub duty: Duty,
    /// The one it got when it joined, so that it keeps it whoever comes after.
    pub portrait: Portrait,
    /// The member whose worktree it has got, to go on with what is there.
    pub takes_over: Option<SessionId>,
    #[serde(default)]
    pub appointment: Appointment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissionState {
    AtWork,
    /// Nobody begins anything until the user lets it go on.
    Stopped(Halt),
    Over(Ending),
}

/// Why a mission has stopped before its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Halt {
    Limit(MissionLimit),
    /// Everybody was silent, and stayed so after whoever leads had been woken.
    Silence,
    /// The script that leads cannot go on. [`Workflow::error`] says why.
    Script,
    /// Nobody of those who were asked has judged the work of a member.
    NoJudge,
    /// One member after the other that was to lead it has failed.
    NoLead,
    /// Judges have found something wrong with a milestone or the whole again and again.
    NotPassed,
    User,
}

/// What a mission needs the user for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standstill<'a> {
    /// It has gone on for so long that nobody begins anything until the user lets it go on.
    Limit(MissionLimit),
    /// Everybody is silent, whoever leads as well.
    Silence,
    /// Nobody of those who were asked has judged the work of a member.
    NoJudge,
    /// One member after the other that was to lead it has failed.
    NoLead,
    /// Judges have found something wrong with a milestone or the whole again and again.
    NotPassed,
    /// Its script cannot go on.
    Script(&'a ScriptError),
    /// The work of its members cannot be joined until the user has mended this. mia tries again by
    /// itself, and the members go on as far as they can.
    Hurdle {
        hurdle: &'a Hurdle,
        since: Timestamp,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ending {
    Reached,
    /// Whoever leads says that it cannot be reached.
    GivenUp,
    /// The user does not want it any more.
    Canceled,
}

impl Terms {
    /// Whether there is what the user has to approve, if the formation needs that.
    pub fn are_complete(&self) -> bool {
        match self.formation.arrangement().needs_approval {
            Some(NeedsApproval::Brief) => self.brief.as_ref().is_some_and(Brief::is_complete),
            Some(NeedsApproval::Script) => {
                let script = self.script.as_deref().unwrap_or_default();
                !script.trim().is_empty()
            }
            None => true,
        }
    }
}

impl Mission {
    pub fn new(
        id: MissionId,
        space: Space,
        session: SessionId,
        terms: Terms,
        worktree: Worktree,
        now: Timestamp,
    ) -> Self {
        let is_led_by_script = terms.formation.arrangement().lead == Leads::Script;
        Self {
            id,
            space,
            session: Some(session),
            terms,
            worktree,
            members: Vec::new(),
            workflow: is_led_by_script.then(Workflow::default),
            state: MissionState::AtWork,
            since: now,
            used: Used::nothing(now),
            is_roused: false,
            hurdle: None,
            read: Vec::new(),
            left_behind: String::new(),
            lost_leads: 0,
            landing: None,
        }
    }

    /// The party address of the session that started and owns this mission.
    pub fn owner_party(&self) -> Party {
        self.session.map_or(Party::Bot(self.space), Party::Session)
    }

    pub fn state(&self) -> MissionState {
        self.state
    }

    /// When it came into its state.
    pub fn since(&self) -> Timestamp {
        self.since
    }

    pub fn used(&self) -> &Used {
        &self.used
    }

    pub fn is_over(&self) -> bool {
        matches!(self.state, MissionState::Over(_))
    }

    pub fn is_at_work(&self) -> bool {
        self.state == MissionState::AtWork
    }

    /// What it needs the user for, if anything.
    pub fn standstill(&self) -> Option<Standstill<'_>> {
        match (self.state, &self.hurdle) {
            (MissionState::Stopped(halt), _) => match halt {
                Halt::Limit(limit) => Some(Standstill::Limit(limit)),
                Halt::Silence => Some(Standstill::Silence),
                Halt::NoJudge => Some(Standstill::NoJudge),
                Halt::NoLead => Some(Standstill::NoLead),
                Halt::NotPassed => Some(Standstill::NotPassed),
                Halt::Script => {
                    let error = self.workflow.as_ref()?.error.as_ref();
                    error.map(Standstill::Script)
                }
                Halt::User => None,
            },
            (MissionState::AtWork, &Some((ref hurdle, since))) => {
                Some(Standstill::Hurdle { hurdle, since })
            }
            _ => None,
        }
    }

    pub fn member(&self, session: SessionId) -> Option<&Member> {
        self.members.iter().find(|member| member.session == session)
    }

    /// The member that leads it, if that is not up to a bot. It may have come to an end already.
    pub fn lead(&self) -> Option<&Member> {
        let mut members = self.members.iter();
        members.rfind(|member| member.duty == Duty::Lead)
    }

    /// What a member does to the project.
    pub fn manner(&self, member: &Member) -> Manner {
        member.duty.manner(&self.terms.duties)
    }

    /// What a member can be there for.
    pub fn duties(&self) -> impl Iterator<Item = Duty> {
        Duty::of_members(&self.terms.duties)
    }

    /// What the work on an item has to pass: what the formation asks for, and `more`.
    pub fn gate(&self, more: Vec<Duty>) -> Result<Gate, PartError> {
        let custom = &self.terms.duties;
        let mut added = more.iter();
        if let Some(other) = added.find(|duty| duty.manner(custom) != Manner::Judges) {
            return Err(PartError::NoJudge(other.name(custom).into()));
        }
        let always = self.terms.formation.arrangement().gate;
        Ok(Gate::new(always.iter().cloned().chain(more)))
    }

    /// Somebody is about to begin a turn for it. `false` means that they must not.
    pub fn begin_turn(&mut self, now: Timestamp) -> bool {
        if self.is_at_work()
            && let Some(limit) = self.used.reached(&self.terms.limits, now)
        {
            self.enter(MissionState::Stopped(Halt::Limit(limit)), now);
        }
        if self.is_at_work() {
            self.used.turns += 1;
        }
        self.is_at_work()
    }

    /// A member, or whoever leads, has used these tokens.
    pub fn use_tokens(&mut self, by: SessionId, usage: &Usage) {
        *self.used.tokens.entry(by).or_default() += usage.input + usage.output;
    }

    /// Somebody has read the board up to here.
    pub fn has_read(&mut self, reader: Party, up_to: MessageId) {
        match self.read.iter_mut().find(|(party, _)| *party == reader) {
            Some((_, read)) => *read = up_to.max(*read),
            None => self.read.push((reader, up_to)),
        }
    }

    /// `None` if this reader has not been there yet.
    pub fn read_up_to(&self, reader: Party) -> Option<MessageId> {
        let mut read = self.read.iter();
        read.find(|(party, _)| *party == reader).map(|(_, it)| *it)
    }

    /// Something has come of it that whoever leads was woken.
    pub fn stir(&mut self) {
        self.is_roused = false;
    }

    /// Everybody is silent, and nothing is to come by itself. `true` means that whoever leads is
    /// to be woken, which is a turn like any other. If that has not helped the last time, it stops,
    /// and the user is asked.
    pub fn fall_silent(&mut self, now: Timestamp) -> bool {
        if self.is_roused && self.is_at_work() {
            self.enter(MissionState::Stopped(Halt::Silence), now);
        }
        self.is_roused = true;
        self.begin_turn(now)
    }

    /// The work of a member cannot be joined, and only the user can mend that. As long as it is for
    /// the same reason, they are asked once.
    pub fn meet(&mut self, hurdle: Hurdle, now: Timestamp) {
        let is_same = |old: &Hurdle| mem::discriminant(old) == mem::discriminant(&hurdle);
        let known = self.hurdle.as_ref().filter(|(old, _)| is_same(old));
        let since = known.map_or(now, |(_, since)| *since);
        self.hurdle = Some((hurdle, since));
    }

    /// Nothing keeps the work of the members from being joined, as far as mia knows.
    pub fn pass_hurdle(&mut self) {
        self.hurdle = None;
    }

    /// The script that leads it cannot go on, so the user is asked.
    pub fn fail(&mut self, error: ScriptError, now: Timestamp) {
        if let Some(workflow) = &mut self.workflow {
            workflow.error = Some(error);
        }
        self.enter(MissionState::Stopped(Halt::Script), now);
    }

    /// The user stops it for now.
    pub fn stop(&mut self, now: Timestamp) {
        if !self.is_over() {
            self.enter(MissionState::Stopped(Halt::User), now);
        }
    }

    /// Nobody judges what a member has done, so it cannot get any further by itself.
    pub fn lack_judge(&mut self, now: Timestamp) {
        if self.is_at_work() {
            self.enter(MissionState::Stopped(Halt::NoJudge), now);
        }
    }

    /// Nobody in the team can lead it, so it cannot get any further by itself.
    pub fn lack_lead(&mut self, now: Timestamp) {
        if self.is_at_work() {
            self.enter(MissionState::Stopped(Halt::NoLead), now);
        }
    }

    /// The member that led it has come to an end, so that another one can go on from there.
    pub fn change_lead(&mut self, left_behind: String) {
        self.left_behind = left_behind;
        self.lost_leads = 0;
    }

    /// The member that led it is gone without having come to an end. `true` means that another one
    /// is to go on. If that one was lost as well, the user is asked.
    pub fn lose_lead(&mut self, now: Timestamp) -> bool {
        self.lost_leads += 1;
        if self.lost_leads >= LOST_LEADS && self.is_at_work() {
            self.enter(MissionState::Stopped(Halt::NoLead), now);
        }
        self.is_at_work()
    }

    /// Something is wrong with a milestone or the whole, however often it is sent back.
    pub fn fail_to_pass(&mut self, now: Timestamp) {
        if self.is_at_work() {
            self.enter(MissionState::Stopped(Halt::NotPassed), now);
        }
    }

    /// The user lets it go on with fresh counts, whatever kept it from that.
    pub fn go_on(&mut self, now: Timestamp) {
        self.enter(MissionState::AtWork, now);
        self.used = Used::nothing(now);
        self.is_roused = false;
        self.pass_hurdle();
        self.lost_leads = 0;
        if let Some(workflow) = &mut self.workflow {
            workflow.retry();
        }
    }

    /// Sets how far it may go before it asks the user. Returns whether a limit that had stopped it
    /// is now wide enough to go on.
    pub fn set_limits(&mut self, limits: MissionLimits, now: Timestamp) -> bool {
        self.terms.limits = limits;
        let was_at_limit = matches!(self.state, MissionState::Stopped(Halt::Limit(_)));
        let may_go_on = was_at_limit && self.used.reached(&self.terms.limits, now).is_none();
        if may_go_on {
            self.enter(MissionState::AtWork, now);
            self.is_roused = false;
        }
        may_go_on
    }

    pub fn end(&mut self, ending: Ending, now: Timestamp) {
        self.enter(MissionState::Over(ending), now);
    }

    fn enter(&mut self, state: MissionState, now: Timestamp) {
        if self.state != state {
            self.state = state;
            self.since = now;
        }
    }
}

impl Workbench {
    pub fn mission(&self, id: MissionId) -> Option<&Mission> {
        self.missions.iter().find(|mission| mission.id == id)
    }

    /// Whether the user has agreed to the script of these terms before, so that it need not wait for
    /// them once more.
    pub fn has_run_script(&self, terms: &Terms) -> bool {
        let mut led = self.missions.iter().filter(|it| it.workflow.is_some());
        led.any(|mission| mission.terms.script == terms.script)
    }

    /// What the members of a mission with these terms may do without asking. As long as the user
    /// has not said so for them, that follows from the session that has begun it, and its bot.
    pub fn permission_of_members(
        &self,
        terms: &Terms,
        space: Space,
        begun_by: Option<SessionId>,
    ) -> PermissionMode {
        terms.permission.unwrap_or_else(|| {
            let host = begun_by.and_then(|host| self.session(host));
            let host = host.map_or_else(PermissionMode::default, |host| host.permission);
            let bot = self.bot(space.bot).map(|bot| bot.permission);
            PermissionMode::of_worker(host, bot.unwrap_or_default())
        })
    }

    /// The mission that a session takes part in as a member.
    pub fn mission_of(&self, session: SessionId) -> Option<&Mission> {
        let mut missions = self.missions.iter();
        missions.find(|mission| mission.member(session).is_some())
    }

    /// The mission whose branch is landed through this session.
    pub fn landed_mission(&self, session: SessionId) -> Option<&Mission> {
        let mut missions = self.missions.iter();
        missions.find(|mission| mission.landing == Some(session))
    }

    /// The mission that a message is about, as long as that is not over: one of its members has
    /// sent it or is to get it.
    pub fn mission_about(&self, message: &Message) -> Option<&Mission> {
        let of = |party| match party {
            Party::Worker(session) => self.mission_of(session),
            Party::Bot(_) | Party::Session(_) => None,
        };
        let mission = of(message.from).or_else(|| of(message.to));
        mission.filter(|mission| !mission.is_over())
    }

    /// The mission that an item belongs to while that goes on, as its goal or as a part of it.
    pub fn mission_with(&self, item: &Item) -> Option<&Mission> {
        let part = item.part.as_ref();
        let mut open = self.missions.iter().filter(|mission| !mission.is_over());
        open.find(|it| it.terms.goal == item.id || part.is_some_and(|part| part.mission == it.id))
    }

    /// Whoever has given a worker its job and hears what comes of it. For a member that is who
    /// leads the mission, whichever bot the member is, and for a member that leads it the session
    /// that started the mission.
    pub fn superior(&self, worker: &Session) -> Option<Party> {
        let Role::Worker { space, parent, .. } = worker.role else {
            return None;
        };
        if let Some(mission) = self.mission_of(worker.id) {
            let leads = |member: &Member| member.duty == Duty::Lead;
            let lead = mission
                .lead()
                .filter(|_| !mission.member(worker.id).is_some_and(leads));
            return Some(
                lead.map_or_else(|| mission.owner_party(), |lead| Party::Worker(lead.session)),
            );
        }
        if let Some(mission) = self.landed_mission(worker.id) {
            return Some(mission.owner_party());
        }
        Some(parent.map_or(Party::Bot(space), Party::Session))
    }

    /// The mission that somebody leads from a session, as a bot or as a member.
    pub fn mission_led_from(&self, session: &Session) -> Option<&Mission> {
        match session.role {
            Role::Home(_) | Role::Run { .. } => {
                let mission = self.mission_of_session(session.id);
                mission.filter(|it| it.terms.formation.arrangement().lead == Leads::Bot)
            }
            Role::Worker { .. } => {
                let mission = self.mission_of(session.id).filter(|it| !it.is_over());
                mission.filter(|it| it.lead().is_some_and(|lead| lead.session == session.id))
            }
            Role::Direct => None,
        }
    }

    /// The session that started and owns `mission`, falling back to the primary Home of its space
    /// for records stored before missions carried an explicit session.
    pub fn mission_owner_session(&self, mission: &Mission) -> Option<&Session> {
        match mission.session {
            Some(id) => self.session(id),
            None => self.home(mission.space),
        }
    }

    /// The active mission hosted by `session`, whether led by the bot, a member, or a script.
    pub fn mission_of_session(&self, session: SessionId) -> Option<&Mission> {
        self.missions.iter().find(|mission| {
            !mission.is_over()
                && self
                    .mission_owner_session(mission)
                    .is_some_and(|owner| owner.id == session)
        })
    }

    /// All active missions running in `space` across concurrent sessions.
    pub fn missions_in(&self, space: Space) -> impl Iterator<Item = &Mission> {
        self.missions
            .iter()
            .filter(move |mission| mission.space == space && !mission.is_over())
    }
}

/// What the user has set for missions, in the form it is stored in: as JSON under
/// [`MissionSettings::NAME`]. A mission takes a copy when it begins.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MissionSettings {
    pub limits: MissionLimits,
    /// The duties that the user has added to those that mia knows.
    pub duties: Vec<CustomDuty>,
}

impl MissionSettings {
    /// The part of the settings that holds this.
    pub const NAME: &str = "missions";
}

/// How far a mission goes before it asks the user. `None` on any field means no limit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MissionLimits {
    /// Members that work at the same time. The others wait for a place. `None` is no limit.
    pub members: Option<usize>,
    /// Agent turns, those of whoever leads among them. `None` is no limit.
    pub turns: Option<u32>,
    /// Tokens without what came from a cache. Only what agents report can be counted. `None` is
    /// no limit.
    pub tokens: Option<u64>,
    /// Wall-clock duration before pausing for user confirmation. `None` is no limit.
    pub time: Option<SignedDuration>,
}

impl MissionLimits {
    pub fn unlimited() -> Self {
        Self {
            members: None,
            turns: None,
            tokens: None,
            time: None,
        }
    }
}

impl Default for MissionLimits {
    fn default() -> Self {
        Self {
            members: Some(16),
            turns: Some(10_000),
            tokens: Some(100_000_000),
            time: Some(SignedDuration::from_hours(168)),
        }
    }
}

/// A limit at which a mission stops until the user lets it go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissionLimit {
    Turns,
    Tokens,
    Time,
}

/// What a mission has used since it began, or since the user last let it go on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub turns: u32,
    pub since: Timestamp,
    /// The tokens of each member and of whoever leads.
    tokens: BTreeMap<SessionId, u64>,
}

impl Used {
    pub fn nothing(now: Timestamp) -> Self {
        Self {
            turns: 0,
            since: now,
            tokens: BTreeMap::new(),
        }
    }

    pub fn tokens(&self) -> u64 {
        self.tokens.values().sum()
    }

    pub fn tokens_of(&self, session: SessionId) -> u64 {
        self.tokens.get(&session).copied().unwrap_or_default()
    }

    /// The limit that keeps another turn from beginning.
    pub fn reached(&self, limits: &MissionLimits, now: Timestamp) -> Option<MissionLimit> {
        if limits.turns.is_some_and(|limit| self.turns >= limit) {
            Some(MissionLimit::Turns)
        } else if limits.tokens.is_some_and(|limit| self.tokens() >= limit) {
            Some(MissionLimit::Tokens)
        } else if limits
            .time
            .is_some_and(|limit| now.duration_since(self.since) >= limit)
        {
            Some(MissionLimit::Time)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{
        AgentChoice, AgentId, Bot, CommitId, Need, PermissionMode, Portrait, Requirement,
        SessionState,
    };

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(60 * minute).unwrap()
    }

    fn space(n: u128) -> Space {
        Space {
            bot: id(n),
            project: Some(id(1)),
        }
    }

    /// One that began at minute 0 and may take three turns and an hour.
    fn mission(n: u128) -> Mission {
        let worktree = Worktree {
            repository: "/work/decoder/.git".into(),
            path: "/data/worktrees/decoder/faster-1".into(),
            folder: "/data/worktrees/decoder/faster-1".into(),
            branch: "mia/faster-1".into(),
            start: CommitId("0199abc".into()),
            target: Some("main".into()),
            left_out: 0,
        };
        let limits = MissionLimits {
            turns: Some(3),
            time: Some(SignedDuration::from_mins(60)),
            ..MissionLimits::default()
        };
        let terms = Terms {
            goal: id(1),
            formation: Formation::Orchestrator,
            limits,
            duties: Vec::new(),
            team: None,
            brief: None,
            script: None,
            args: Map::new(),
            permission: None,
        };
        Mission::new(id(n), space(n), id(n), terms, worktree, at(0))
    }

    fn begun(mission: &mut Mission, minute: i64) -> usize {
        (0..9).filter(|_| mission.begin_turn(at(minute))).count()
    }

    #[test]
    fn what_the_user_has_to_approve_must_be_there() {
        let requirement = |check: &str| Requirement {
            text: "It is fast.".into(),
            check: check.into(),
        };
        let brief = |requirements| Brief {
            requirements,
            off_limits: vec!["The API".into()],
        };
        let whole = brief(vec![requirement("The benchmark takes a second.")]);
        let vague = brief(vec![requirement("It is fast."), requirement(" ")]);
        let with = |formation, brief: Option<&Brief>, script: Option<&str>| {
            let terms = Terms {
                formation,
                brief: brief.cloned(),
                script: script.map(Into::into),
                ..mission(1).terms
            };
            terms.are_complete()
        };
        use Formation::*;
        assert!(with(Orchestrator, None, None) && with(Swarm, None, None));
        assert!(with(Teamwork, Some(&whole), None));
        for wrong in [None, Some(&brief(Vec::new())), Some(&vague)] {
            assert!(!with(Teamwork, wrong, Some("print()")));
        }
        assert!(with(Workflow, None, Some("print()")));
        assert!(!with(Workflow, Some(&whole), None) && !with(Workflow, None, Some(" \n")));
    }

    #[test]
    fn a_gate_is_what_the_formation_asks_for_and_what_whoever_leads_adds() {
        let mut mission = mission(1);
        let custom = |n, name: &str, manner| CustomDuty {
            id: id(n),
            name: name.into(),
            text: String::new(),
            manner,
        };
        mission.terms.duties = vec![
            custom(1, "security", Manner::Judges),
            custom(2, "translate", Manner::Changes),
        ];
        let [security, translate, unknown] = [1, 2, 3].map(|n| Duty::Custom(id(n)));
        let duties = |mission: &Mission, more: &[&Duty]| {
            let gate = mission.gate(more.iter().copied().cloned().collect());
            gate.map(|gate| gate.duties().to_vec())
        };
        assert_eq!(duties(&mission, &[]), Ok(Vec::new()));
        assert_eq!(duties(&mission, &[&security]), Ok(vec![security.clone()]));

        mission.terms.formation = Formation::Swarm;
        assert_eq!(duties(&mission, &[]), Ok(vec![Duty::Review]));
        let both = [Duty::Review, security.clone()];
        assert_eq!(duties(&mission, &[&security, &both[0]]), Ok(both.into()));

        for (duty, name) in [
            (Duty::Build, "build"),
            (Duty::Lead, "lead"),
            (translate, "translate"),
            (unknown, "gone"),
        ] {
            let refused = duties(&mission, &[&security, &duty]);
            assert_eq!(refused, Err(PartError::NoJudge(name.into())));
        }
    }

    #[test]
    fn a_mission_stops_at_its_limit_until_the_user_lets_it_go_on() {
        let mut mission = mission(1);
        assert_eq!(begun(&mut mission, 5), 3);
        let stopped = MissionState::Stopped(Halt::Limit(MissionLimit::Turns));
        assert_eq!((mission.state(), mission.since()), (stopped, at(5)));

        mission.go_on(at(100));
        assert!(mission.begin_turn(at(159)));
        assert!(!mission.begin_turn(at(160)));
        let stopped = MissionState::Stopped(Halt::Limit(MissionLimit::Time));
        assert_eq!((mission.state(), mission.since()), (stopped, at(160)));
    }

    #[test]
    fn tokens_count_as_far_as_they_are_reported_and_not_from_a_cache() {
        let mut mission = mission(1);
        mission.terms.limits.tokens = Some(1000);
        let mut uses = |session, input, output| {
            let cached = 9000;
            let usage = Usage {
                input,
                cached,
                output,
            };
            mission.use_tokens(id(session), &usage);
            mission.begin_turn(at(1))
        };
        assert!(uses(1, 600, 300));
        assert!(uses(2, 90, 9));
        assert!(!uses(1, 1, 0));
        let stopped = MissionState::Stopped(Halt::Limit(MissionLimit::Tokens));
        assert_eq!(mission.state(), stopped);
        let used = [1, 2, 3].map(|session| mission.used().tokens_of(id(session)));
        assert_eq!((used, mission.used().tokens()), ([901, 99, 0], 1000));
    }

    #[test]
    fn nothing_begins_in_a_mission_that_the_user_has_stopped_or_that_is_over() {
        let mut mission = mission(1);
        mission.stop(at(1));
        assert_eq!(begun(&mut mission, 2), 0);
        assert_eq!(mission.state(), MissionState::Stopped(Halt::User));
        mission.go_on(at(3));
        mission.end(Ending::Reached, at(4));
        mission.stop(at(5));
        assert_eq!(begun(&mut mission, 5), 0);
        let over = MissionState::Over(Ending::Reached);
        assert_eq!((mission.state(), mission.since()), (over, at(4)));
    }

    #[test]
    fn whoever_leads_is_woken_from_a_silence_once_and_then_the_user_is_asked() {
        let mut mission = mission(1);
        assert!(mission.fall_silent(at(1)));
        mission.stir();
        assert!(mission.fall_silent(at(2)));
        assert!(!mission.fall_silent(at(3)));
        let stopped = MissionState::Stopped(Halt::Silence);
        assert_eq!((mission.state(), mission.since()), (stopped, at(3)));
        assert!(!mission.fall_silent(at(4)));
        assert_eq!(mission.used().turns, 2);
        mission.go_on(at(5));
        assert!(mission.fall_silent(at(6)));
    }

    #[test]
    fn after_two_leads_that_were_lost_the_user_is_asked() {
        let mut mission = mission(1);
        assert!(mission.lose_lead(at(1)));
        mission.change_lead("The table is next.".into());
        assert!(mission.lose_lead(at(2)));
        assert!(!mission.lose_lead(at(3)));
        let stopped = MissionState::Stopped(Halt::NoLead);
        assert_eq!((mission.state(), mission.since()), (stopped, at(3)));
        assert_eq!(mission.left_behind, "The table is next.");
        mission.go_on(at(4));
        assert!(mission.lose_lead(at(5)));
    }

    #[test]
    fn members_answer_to_whoever_leads_and_a_member_that_leads_to_the_bot() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let session = |n, role| Session::new(id(n), role, agent.clone(), at(0));
        let role = Role::Worker {
            space: space(1),
            item: None,
            parent: Some(id(1)),
        };
        let member = |n, duty| Member {
            session: id(n),
            duty,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Appointment::default(),
        };
        let mut mission = mission(1);
        mission.terms.formation = Formation::Teamwork;
        mission.members = vec![
            member(11, Duty::Lead),
            member(12, Duty::Build),
            member(13, Duty::Lead),
        ];
        let sessions = [11, 12, 13, 14].map(|n| session(n, role));
        let mut workbench = Workbench {
            missions: vec![mission],
            sessions: [&sessions[..], &[session(1, Role::Home(space(1)))]].concat(),
            ..Workbench::default()
        };
        let host = Party::Session(id(1));
        let superiors = sessions
            .each_ref()
            .map(|it| workbench.superior(it).unwrap());
        assert_eq!(superiors, [host, Party::Worker(id(13)), host, host]);
        let leading = |workbench: &Workbench| -> Vec<SessionId> {
            let sessions = workbench.sessions.iter();
            let leading = sessions.filter(|it| workbench.mission_led_from(it).is_some());
            leading.map(|session| session.id).collect()
        };
        assert_eq!(leading(&workbench), [id(13)]);
        workbench.missions[0].terms.formation = Formation::Swarm;
        workbench.missions[0]
            .members
            .retain(|it| it.duty != Duty::Lead);
        assert_eq!(leading(&workbench), [id(1)]);
        workbench.missions[0].end(Ending::Reached, at(9));
        assert!(leading(&workbench).is_empty());
    }

    #[test]
    fn a_mission_is_found_by_its_members_and_by_its_session_while_it_goes_on() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let mut first = mission(1);
        let member = |n| Member {
            session: id(n),
            duty: Duty::Build,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Appointment::default(),
        };
        first.members = vec![member(11), member(12)];
        let second_in_same_space = Mission::new(
            id(3),
            space(1),
            id(30),
            first.terms.clone(),
            first.worktree.clone(),
            at(0),
        );
        let mut workbench = Workbench {
            sessions: vec![
                Session::new(id(1), Role::Home(space(1)), agent.clone(), at(0)),
                Session::new(id(30), Role::Home(space(1)), agent, at(0)),
            ],
            missions: vec![first, mission(2), second_in_same_space],
            ..Workbench::default()
        };
        let of = |session| workbench.mission_of(id(session)).map(|it| it.id);
        assert_eq!((of(12), of(13)), (Some(id(1)), None));
        assert_eq!(
            workbench.mission_of_session(id(1)).map(|it| it.id),
            Some(id(1))
        );
        assert_eq!(
            workbench.mission_of_session(id(30)).map(|it| it.id),
            Some(id(3))
        );
        assert_eq!(workbench.missions_in(space(1)).count(), 2);
        workbench.missions[0].stop(at(1));
        assert_eq!(
            workbench.mission_of_session(id(1)).map(|it| it.id),
            Some(id(1))
        );
        workbench.missions[0].end(Ending::Canceled, at(2));
        assert_eq!(workbench.mission_of_session(id(1)), None);
        assert_eq!(
            workbench.mission_of_session(id(30)).map(|it| it.id),
            Some(id(3))
        );
    }

    #[test]
    fn only_a_mission_that_has_stopped_by_itself_needs_the_user() {
        let mut stopped = mission(1);
        stopped.stop(at(1));
        let mut silent = mission(2);
        silent.fall_silent(at(2));
        silent.fall_silent(at(3));
        let workbench = Workbench {
            missions: vec![stopped, silent, mission(3)],
            ..Workbench::default()
        };
        let needs = |bot: Option<u128>| workbench.overview(bot.map(id), at(9)).needs_you;
        let need = Need::Mission {
            mission: &workbench.missions[1],
            why: Standstill::Silence,
        };
        assert_eq!(need.since(), at(3));
        assert_eq!(needs(None), [need]);
        assert_eq!([1, 2, 3].map(|bot| needs(Some(bot)).len()), [0, 1, 0]);
    }

    #[test]
    fn the_user_is_asked_once_for_what_keeps_the_work_from_being_joined() {
        let mut it = mission(1);
        let failed = |words: &str| Hurdle::Failed(words.into());
        it.meet(failed("tmp_a"), at(1));
        it.meet(failed("tmp_b"), at(2));
        let asks = |mission: &Mission| {
            let workbench = Workbench {
                missions: vec![mission.clone()],
                ..Workbench::default()
            };
            let needs = workbench.overview(None, at(9)).needs_you;
            needs.iter().map(Need::since).collect::<Vec<_>>()
        };
        assert_eq!(asks(&it), [at(1)]);
        let hurdle = &failed("tmp_b");
        let why = Standstill::Hurdle {
            hurdle,
            since: at(1),
        };
        assert_eq!(it.standstill(), Some(why));
        assert!(it.begin_turn(at(3)), "whoever can go on does so");

        it.meet(Hurdle::DiskFull, at(4));
        assert_eq!(asks(&it), [at(4)]);
        it.stop(at(5));
        assert!(asks(&it).is_empty());
        it.go_on(at(6));
        assert!(asks(&it).is_empty());
        it.meet(Hurdle::NoAuthor, at(7));
        it.end(Ending::Canceled, at(8));
        assert!(asks(&it).is_empty());
    }

    #[test]
    fn a_lead_that_was_cut_off_waits_for_the_user_like_a_worker() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let home = |n| Session {
            state: SessionState::Stopped { interrupted: true },
            ..Session::new(id(n), Role::Home(space(n)), agent.clone(), at(0))
        };
        let bots = [1, 2].map(|n| Bot {
            id: id(n),
            name: format!("Bot {n}"),
            position: String::new(),
            job: String::new(),
            portrait: Portrait::for_new_bot(None, &[]),
            agent: agent.clone(),
            mode: None,
            permission: PermissionMode::Ask,
            paused: false,
            paused_in: Default::default(),
            browser: true,
            template: None,
        });
        let workbench = Workbench {
            bots: bots.into(),
            sessions: vec![home(1), home(2)],
            missions: vec![mission(2)],
            ..Workbench::default()
        };
        let needs = workbench.overview(None, at(9)).needs_you;
        assert_eq!(needs, [Need::CutOff(vec![&workbench.sessions[1]])]);
    }

    #[test]
    fn members_report_to_whoever_leads_whichever_bot_they_are() {
        let worker = |n, bot, parent| {
            let agent = AgentChoice {
                agent: AgentId("pi".into()),
                selection: Default::default(),
            };
            let (space, item) = (space(bot), None);
            Session::new(
                id(n),
                Role::Worker {
                    space,
                    item,
                    parent,
                },
                agent,
                at(0),
            )
        };
        let mut mission = mission(1);
        mission.members.push(Member {
            session: id(11),
            duty: Duty::Review,
            portrait: Portrait::for_new_bot(None, &[]),
            takes_over: None,
            appointment: Appointment::default(),
        });
        let workbench = Workbench {
            missions: vec![mission],
            ..Workbench::default()
        };
        let superior = |worker| workbench.superior(&worker);
        assert_eq!(superior(worker(11, 2, None)), Some(Party::Session(id(1))));
        assert_eq!(superior(worker(12, 2, None)), Some(Party::Bot(space(2))));
        assert_eq!(
            superior(worker(13, 2, Some(id(50)))),
            Some(Party::Session(id(50)))
        );
    }

    #[test]
    fn legacy_mission_without_session_falls_back_to_primary_home() {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        let mut legacy = mission(1);
        let mut json = serde_json::to_value(&legacy).unwrap();
        json.as_object_mut().unwrap().remove("session");
        legacy = serde_json::from_value(json).unwrap();
        assert_eq!(legacy.session, None);
        assert_eq!(legacy.owner_party(), Party::Bot(space(1)));

        let home1 = Session::new(id(10), Role::Home(space(1)), agent.clone(), at(0));
        let home2 = Session::new(id(20), Role::Home(space(1)), agent, at(1));
        let workbench = Workbench {
            sessions: vec![home1, home2],
            missions: vec![legacy],
            ..Workbench::default()
        };
        assert_eq!(
            workbench
                .mission_owner_session(&workbench.missions[0])
                .map(|s| s.id),
            Some(id(10))
        );
        assert!(workbench.mission_of_session(id(10)).is_some());
        assert!(workbench.mission_of_session(id(20)).is_none());
    }

    #[test]
    fn a_member_can_have_any_duty_but_to_lead() {
        let mut mission = mission(1);
        mission.terms.duties.push(CustomDuty {
            id: id(1),
            name: "translate".into(),
            text: String::new(),
            manner: Manner::Changes,
        });
        let duties: Vec<_> = Duty::of_members(&mission.terms.duties).collect();
        let names = duties.iter().map(|duty| duty.name(&mission.terms.duties));
        let expected = [
            "explore",
            "build",
            "review",
            "challenge",
            "audit",
            "translate",
        ];
        assert_eq!(names.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn what_the_user_has_not_set_is_as_usual_and_null_is_unlimited() {
        let settings = serde_json::json!({ "limits": { "turns": 20 } });
        let settings: MissionSettings = serde_json::from_value(settings).unwrap();
        let expected = MissionLimits {
            turns: Some(20),
            ..MissionLimits::default()
        };
        assert_eq!(settings.limits, expected);
        assert_eq!(
            (expected.members, expected.tokens, expected.time),
            (
                Some(16),
                Some(100_000_000),
                Some(SignedDuration::from_hours(168))
            )
        );

        let unlimited = MissionLimits::unlimited();
        let stored = serde_json::to_value(&unlimited).unwrap();
        let restored: MissionLimits = serde_json::from_value(stored).unwrap();
        assert_eq!(restored, unlimited);

        let mut mission = mission(2);
        mission.terms.limits = unlimited;
        mission.use_tokens(
            id(1),
            &Usage {
                input: u64::MAX / 2,
                cached: 0,
                output: 1000,
            },
        );
        assert!(mission.begin_turn(at(1_000_000)));
        assert!(mission.is_at_work());
    }
}
