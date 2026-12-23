use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use jiff::Timestamp;
use serde_json::Value;

use crate::{
    Automation, AutomationId, Bot, BotId, Chain, Decision, Delivery, Eyes, Item, ItemId, ItemState,
    Message, MessageId, Outcome, Project, ProjectId, Role, Session, SessionId, SessionState,
    Setback,
};

/// Everything mia knows at one moment, each list in the order its entries were first saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workbench {
    pub projects: Vec<Project>,
    pub bots: Vec<Bot>,
    pub sessions: Vec<Session>,
    pub items: Vec<Item>,
    // These two grow without end and seldom change, so copies of the workbench share them.
    pub chains: Arc<Vec<Chain>>,
    pub messages: Arc<Vec<Message>>,
    pub automations: Vec<Automation>,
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need<'a> {
    Decision {
        item: &'a Item,
        decision: &'a Decision,
    },
    /// The agent has a dialog open, or its last turn failed.
    Session(&'a Session),
    /// It fails, maybe for the tenth time, and goes on trying.
    Automation {
        automation: &'a Automation,
        setback: &'a Setback,
    },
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

impl Need<'_> {
    pub fn since(&self) -> Timestamp {
        match self {
            Self::Decision { item, .. } => item.since(),
            Self::Session(session) => session.since,
            Self::Automation { setback, .. } => setback.since,
        }
    }
}

impl Work<'_> {
    pub fn since(&self) -> Timestamp {
        match self {
            Self::Item { item, .. } => item.since(),
            Self::Session(session) => session.since,
        }
    }
}

impl Workbench {
    pub fn project(&self, id: ProjectId) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    pub fn bot(&self, id: BotId) -> Option<&Bot> {
        self.bots.iter().find(|bot| bot.id == id)
    }

    pub fn session(&self, id: SessionId) -> Option<&Session> {
        self.sessions.iter().find(|session| session.id == id)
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
        let place = self.messages.binary_search_by_key(&id, |it| it.id);
        Some(&self.messages[place.ok()?])
    }

    /// The session in which a bot and the user talk.
    pub fn home(&self, bot: BotId) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|session| session.role == Role::Home(bot))
    }

    /// The sessions an item was worked on in, the first one first.
    pub fn workers(&self, item: ItemId) -> impl DoubleEndedIterator<Item = &Session> {
        self.sessions
            .iter()
            .filter(move |session| session.item() == Some(item))
    }

    /// Where the user can follow an item: a running worker, or else the last one, or else the
    /// Home of its owner.
    pub fn session_of(&self, item: &Item) -> Option<&Session> {
        let running = self
            .workers(item.id)
            .rfind(|worker| worker.state.is_running());
        running
            .or_else(|| self.workers(item.id).next_back())
            .or_else(|| self.home(item.owner))
    }

    /// How a bot is doing, taking all its sessions and items together.
    pub fn eyes(&self, bot: &Bot, now: Timestamp) -> Eyes {
        if bot.paused {
            return Eyes::Paused;
        }
        let asks = self
            .items
            .iter()
            .any(|item| item.owner == bot.id && matches!(item.state(), ItemState::NeedsYou(_)));
        let mut automations = self.automations.iter().filter(|it| it.bot == bot.id);
        let fails = automations.any(|automation| automation.complaint().is_some());
        let sessions = self
            .sessions
            .iter()
            .filter(|session| session.bot() == Some(bot.id) && !self.is_failed_run(session))
            .map(|session| Eyes::of(&session.state, now));
        sessions
            .chain(asks.then_some(Eyes::NeedsYou))
            .chain(fails.then_some(Eyes::Failed))
            .max()
            .unwrap_or(Eyes::Idle)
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
        let Some(party) = session.receives_for() else {
            return 0;
        };
        self.messages
            .iter()
            .filter(|message| message.to == party && message.delivery == Delivery::Waiting)
            .count()
    }

    /// What goes on with everyone, or with one bot. A bot's overview leaves its Home out while
    /// that works, because the user finds it at the bot.
    pub fn overview(&self, bot: Option<BotId>, now: Timestamp) -> Overview<'_> {
        let concerns = |other: Option<BotId>| bot.is_none() || other == bot;
        let needs_user =
            |session: &Session| session.state.needs_user(now) && !self.is_failed_run(session);
        let waits = |session: &Session| session.state.waits_until(now).is_some();
        let mut workers = HashMap::<ItemId, Vec<&Session>>::new();
        for session in &self.sessions {
            if let Some(item) = session.item() {
                workers.entry(item).or_default().push(session);
            }
        }

        let mut overview = Overview::default();
        let mut listed = HashSet::new();
        for item in self.items.iter().filter(|item| concerns(Some(item.owner))) {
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

        for session in self
            .sessions
            .iter()
            .filter(|session| concerns(session.bot()))
        {
            let is_home = matches!(session.role, Role::Home(_));
            let has_its_place = listed.contains(&session.id) || is_home && bot.is_some();
            if needs_user(session) {
                overview.needs_you.push(Need::Session(session));
            } else if session.state.is_running() {
                if !has_its_place {
                    overview.in_progress.push(Work::Session(session));
                }
            } else if waits(session) {
                if !has_its_place {
                    overview.waiting.push(Work::Session(session));
                }
            } else if !is_home && session.item().is_none() {
                overview.quiet.push(session);
            }
        }

        let automations = self.automations.iter();
        let failing = automations
            .filter(|automation| concerns(Some(automation.bot)))
            .filter_map(|automation| {
                let setback = automation.complaint()?;
                Some(Need::Automation {
                    automation,
                    setback,
                })
            });
        overview.needs_you.extend(failing);

        overview.needs_you.sort_by_key(Need::since);
        for list in [
            &mut overview.in_progress,
            &mut overview.waiting,
            &mut overview.planned,
        ] {
            list.sort_by_key(|work| Reverse(work.since()));
        }
        overview.quiet.sort_by_key(|session| Reverse(session.since));
        overview.closed.sort_by_key(|item| Reverse(item.since()));
        overview
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{
        AgentChoice, AgentId, Dialog, Face, Failure, Kind, MessageId, Party, PermissionMode, Plan,
        Planner, RunIn, Schedule, Wake,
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
            job: String::new(),
            face: Face::default(),
            agent: agent(),
            mode: None,
            permission: PermissionMode::Ask,
            paused: false,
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
            bot: id(bot),
            item: item.map(id),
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
            id(owner),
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
                    Need::Session(s) => session(s),
                    Need::Automation { automation, .. } => {
                        1000 + Uuid::from(automation.id).as_u128() as i128
                    }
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
    fn decisions_dialogs_and_failures_need_the_user_and_the_oldest_comes_first() {
        let mut merge = item(1, 1);
        merge.ask(decision(), at(30)).unwrap();
        let workbench = Workbench {
            items: vec![merge],
            sessions: vec![
                session(20, Role::Home(id(1)), asking()),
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
        planned = Item::new(planned.id, 1, String::new(), String::new(), id(1), at(1));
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

    #[test]
    fn what_has_reached_a_limit_with_a_known_end_is_waiting() {
        let mut workbench = Workbench {
            items: vec![item(1, 1)],
            sessions: vec![
                worker(11, 1, Some(1), limited()),
                session(12, Role::Direct, limited()),
                session(13, Role::Home(id(1)), limited()),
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
                session(4, Role::Home(id(1)), SessionState::Unknown),
                session(5, Role::Home(id(2)), SessionState::Idle(None)),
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
                session(3, Role::Home(id(1)), SessionState::Working),
                session(4, Role::Home(id(2)), asking()),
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

    #[test]
    fn the_eyes_of_a_bot_show_the_most_urgent_of_its_sessions_and_items() {
        let mut workbench = Workbench {
            bots: vec![bot(1)],
            ..Default::default()
        };
        let eyes = |workbench: &Workbench| workbench.eyes(&workbench.bots[0], at(50));
        assert_eq!(eyes(&workbench), Eyes::Idle);
        for (state, expected) in [
            (SessionState::Stopped { interrupted: false }, Eyes::Idle),
            (limited(), Eyes::Idle),
            (SessionState::Unknown, Eyes::Unknown),
            (SessionState::Working, Eyes::Working),
            (failed(), Eyes::Failed),
            (asking(), Eyes::NeedsYou),
        ] {
            let n = 10 + workbench.sessions.len() as u128;
            workbench.sessions.push(worker(n, 1, None, state.clone()));
            assert_eq!(eyes(&workbench), expected, "{state:?}");
        }

        workbench.sessions.clear();
        let mut merge = item(1, 1);
        merge.ask(decision(), at(1)).unwrap();
        workbench.items.push(merge);
        assert_eq!(eyes(&workbench), Eyes::NeedsYou);
        workbench.items[0].owner = id(2);
        assert_eq!(eyes(&workbench), Eyes::Idle);

        workbench.bots[0].paused = true;
        assert_eq!(eyes(&workbench), Eyes::Paused);
    }

    #[test]
    fn an_automation_that_keeps_failing_is_told_of_once() {
        let role = Role::Run {
            bot: id(1),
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
        let mut digest = Automation::new(id(7), id(1), plan, Planner::User, at(0));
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
        assert_eq!(workbench.eyes(&workbench.bots[0], at(50)), Eyes::Failed);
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
        assert_eq!(workbench.eyes(&workbench.bots[0], at(50)), Eyes::Idle);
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
            (session(1, Role::Home(id(1)), SessionState::Working), 1),
            (worker(2, 1, Some(1), idle.clone()), 2),
            (worker(3, 1, Some(1), SessionState::Working), 3),
            (worker(4, 1, Some(1), idle), 3),
            (worker(5, 1, Some(1), SessionState::Unknown), 5),
        ] {
            workbench.sessions.push(session);
            assert_eq!(followed(&workbench), Some(expected));
        }
    }

    fn message(n: u64) -> Message {
        Message {
            id: MessageId(n),
            chain: id(1),
            hop: 0,
            from: Party::Bot(id(9)),
            to: Party::Bot(id(1)),
            kind: Kind::Note,
            text: String::new(),
            item: None,
            sent_at: at(0),
            delivery: Delivery::Delivered,
        }
    }

    #[test]
    fn a_message_is_found_by_its_id() {
        let workbench = Workbench {
            messages: Vec::from([2, 5, 9].map(message)).into(),
            ..Default::default()
        };
        assert_eq!(workbench.message(MessageId(5)), Some(&message(5)));
        assert_eq!(workbench.message(MessageId(6)), None);
    }

    #[test]
    fn mail_waits_at_the_home_of_a_bot_and_at_a_worker() {
        let message = |to, delivery| Message {
            to,
            delivery,
            ..message(1)
        };
        let to_bot = Party::Bot(id(1));
        let workbench = Workbench {
            sessions: vec![
                session(1, Role::Home(id(1)), SessionState::Working),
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
}
