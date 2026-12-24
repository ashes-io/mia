use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::{
    CustomDuty, Duty, Formation, ItemId, Manner, MissionId, SessionId, Space, Team, Usage,
    Workbench, Worktree,
};

/// One goal at which several agents work, on a branch that belongs to them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mission {
    pub id: MissionId,
    /// Where the bot is that the user talks to about it.
    pub space: Space,
    pub terms: Terms,
    /// Its branch, where the work of the members comes together. The folder is there only while
    /// somebody looks at it.
    pub worktree: Worktree,
    /// Everybody who has ever taken part, the first one first.
    pub members: Vec<Member>,
    state: MissionState,
    since: Timestamp,
    used: Used,
    /// Whoever leads was woken because everybody was silent, and nothing has come of it so far.
    #[serde(default)]
    is_roused: bool,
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
}

/// A worker that takes part in a mission. Its name is the title of its session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub session: SessionId,
    pub duty: Duty,
    /// The member whose worktree it has got, to go on with what is there.
    #[serde(default)]
    pub takes_over: Option<SessionId>,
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
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ending {
    Reached,
    /// Whoever leads says that it cannot be reached.
    GivenUp,
    /// The user does not want it any more.
    Canceled,
}

impl Mission {
    pub fn new(
        id: MissionId,
        space: Space,
        terms: Terms,
        worktree: Worktree,
        now: Timestamp,
    ) -> Self {
        Self {
            id,
            space,
            terms,
            worktree,
            members: Vec::new(),
            state: MissionState::AtWork,
            since: now,
            used: Used::nothing(now),
            is_roused: false,
        }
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

    pub fn member(&self, session: SessionId) -> Option<&Member> {
        self.members.iter().find(|member| member.session == session)
    }

    /// What a member does to the project.
    pub fn manner(&self, member: &Member) -> Manner {
        member.duty.manner(&self.terms.duties)
    }

    /// What a member can be there for.
    pub fn duties(&self) -> impl Iterator<Item = Duty> {
        let own = Duty::OWN.into_iter().filter(|duty| *duty != Duty::Lead);
        let custom = self.terms.duties.iter();
        own.chain(custom.map(|duty| Duty::Custom(duty.id)))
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

    pub fn use_tokens(&mut self, usage: &Usage) {
        self.used.add(usage);
    }

    /// Something has come of it that whoever leads was woken.
    pub fn stir(&mut self) {
        self.is_roused = false;
    }

    /// Everybody is silent, and nothing is to come by itself. `true` means that whoever leads is
    /// to be woken. If that has not helped the last time, it stops, and the user is asked.
    pub fn fall_silent(&mut self, now: Timestamp) -> bool {
        if self.is_roused {
            self.enter(MissionState::Stopped(Halt::Silence), now);
        } else if self.is_at_work() {
            self.is_roused = true;
        }
        self.is_at_work()
    }

    /// The user stops it for now.
    pub fn stop(&mut self, now: Timestamp) {
        if !self.is_over() {
            self.enter(MissionState::Stopped(Halt::User), now);
        }
    }

    /// The user lets it go on with fresh counts, whatever kept it from that.
    pub fn go_on(&mut self, now: Timestamp) {
        self.enter(MissionState::AtWork, now);
        self.used = Used::nothing(now);
        self.is_roused = false;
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

    /// The mission that a session takes part in as a member.
    pub fn mission_of(&self, session: SessionId) -> Option<&Mission> {
        let mut missions = self.missions.iter();
        missions.find(|mission| mission.member(session).is_some())
    }

    /// The mission that goes on in a space. There is never more than one.
    pub fn mission_in(&self, space: Space) -> Option<&Mission> {
        let mut missions = self.missions.iter();
        missions.find(|mission| mission.space == space && !mission.is_over())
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

/// How far a mission goes before it asks the user. This takes the place of what limits a chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MissionLimits {
    /// Members that work at the same time. The others wait for a place.
    pub members: usize,
    /// Agent turns, those of whoever leads among them.
    pub turns: u32,
    /// Tokens without what came from a cache. Only what agents report can be counted. `None` is
    /// no limit.
    pub tokens: Option<u64>,
    pub time: SignedDuration,
}

impl Default for MissionLimits {
    fn default() -> Self {
        Self {
            members: 4,
            turns: 200,
            tokens: None,
            time: SignedDuration::from_hours(8),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub turns: u32,
    pub tokens: u64,
    pub since: Timestamp,
}

impl Used {
    pub fn nothing(now: Timestamp) -> Self {
        Self {
            turns: 0,
            tokens: 0,
            since: now,
        }
    }

    pub fn add(&mut self, usage: &Usage) {
        self.tokens += usage.input + usage.output;
    }

    /// The limit that keeps another turn from beginning.
    pub fn reached(&self, limits: &MissionLimits, now: Timestamp) -> Option<MissionLimit> {
        let is_over = |limit: u64| self.tokens >= limit;
        if self.turns >= limits.turns {
            Some(MissionLimit::Turns)
        } else if limits.tokens.is_some_and(is_over) {
            Some(MissionLimit::Tokens)
        } else if now.duration_since(self.since) >= limits.time {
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
    use crate::CommitId;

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
            turns: 3,
            time: SignedDuration::from_mins(60),
            ..MissionLimits::default()
        };
        let terms = Terms {
            goal: id(1),
            formation: Formation::Orchestrator,
            limits,
            duties: Vec::new(),
            team: None,
        };
        Mission::new(id(n), space(n), terms, worktree, at(0))
    }

    fn begun(mission: &mut Mission, minute: i64) -> usize {
        (0..9).filter(|_| mission.begin_turn(at(minute))).count()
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
        let mut uses = |input, output| {
            let cached = 9000;
            mission.use_tokens(&Usage {
                input,
                cached,
                output,
            });
            mission.begin_turn(at(1))
        };
        assert!(uses(600, 399));
        assert!(!uses(1, 0));
        let stopped = MissionState::Stopped(Halt::Limit(MissionLimit::Tokens));
        assert_eq!(mission.state(), stopped);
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
        mission.go_on(at(5));
        assert!(mission.fall_silent(at(6)));
    }

    #[test]
    fn a_mission_is_found_by_its_members_and_by_its_space_while_it_goes_on() {
        let mut first = mission(1);
        let member = |n| Member {
            session: id(n),
            duty: Duty::Build,
            takes_over: None,
        };
        first.members = vec![member(11), member(12)];
        let mut workbench = Workbench {
            missions: vec![first, mission(2)],
            ..Workbench::default()
        };
        let of = |session| workbench.mission_of(id(session)).map(|it| it.id);
        assert_eq!((of(12), of(13)), (Some(id(1)), None));
        let within = |workbench: &Workbench| workbench.mission_in(space(1)).map(|it| it.id);
        assert_eq!(within(&workbench), Some(id(1)));
        workbench.missions[0].stop(at(1));
        assert_eq!(within(&workbench), Some(id(1)));
        workbench.missions[0].end(Ending::Canceled, at(2));
        assert_eq!(within(&workbench), None);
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
        let duties: Vec<_> = mission.duties().collect();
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
    fn what_the_user_has_not_set_is_as_usual() {
        let settings = serde_json::json!({ "limits": { "turns": 20 } });
        let settings: MissionSettings = serde_json::from_value(settings).unwrap();
        let expected = MissionLimits {
            turns: 20,
            ..MissionLimits::default()
        };
        assert_eq!(settings.limits, expected);
        assert_eq!((expected.members, expected.tokens), (4, None));
    }
}
