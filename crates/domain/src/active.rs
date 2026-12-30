use std::collections::HashSet;

use jiff::{Timestamp, civil::Date};

use crate::{BotId, Decided, Item, ItemState, Need, Session, Work, Workbench};

/// A session in which something goes on, or would if somebody else did their part.
#[derive(Clone, Debug, PartialEq)]
pub enum Active<'a> {
    /// The user can say here what `need` is about. If there is more, this has waited longest.
    NeedsYou {
        session: &'a Session,
        need: Need<'a>,
    },
    AtWork(&'a Session),
    Waits {
        session: &'a Session,
        /// What its item waits for, in the words of the bot. Without that, a limit has to end.
        on: Option<&'a str>,
    },
}

impl<'a> Active<'a> {
    pub fn session(&self) -> &'a Session {
        match self {
            Self::NeedsYou { session, .. }
            | Self::AtWork(session)
            | Self::Waits { session, .. } => session,
        }
    }
}

impl Workbench {
    /// Every session that needs the user, then every one at work, then those that wait, each of
    /// them once. Whoever has been there for longest comes first, so that nobody moves when
    /// another one joins.
    pub fn active(&self, now: Timestamp) -> Vec<Active<'_>> {
        let overview = self.overview(None, now);
        let needs = overview.needs_you.into_iter().flat_map(|need| {
            let sessions = match &need {
                Need::Decision { item, .. } => {
                    let asker = item
                        .asker
                        .and_then(|asker| self.session(asker))
                        .filter(|session| !session.archived);
                    asker
                        .or_else(|| self.session_of(item))
                        .into_iter()
                        .collect()
                }
                Need::Changes { worker, .. } => vec![*worker],
                Need::Session(session) | Need::Page { session, .. } => vec![*session],
                Need::Mission { mission, .. } => self
                    .mission_owner_session(mission)
                    .filter(|session| !session.archived)
                    .into_iter()
                    .collect(),
                Need::Proposal(proposal) => self
                    .session(proposal.session)
                    .filter(|session| !session.archived)
                    .into_iter()
                    .collect(),
                Need::CutOff(workers) => {
                    let one = |worker| Active::NeedsYou {
                        session: worker,
                        need: Need::CutOff(vec![worker]),
                    };
                    return workers.iter().copied().map(one).collect::<Vec<_>>();
                }
                // These are about no session of their own.
                Need::Automation { .. } | Need::Chain { .. } | Need::Unconfirmed { .. } => vec![],
            };
            let one = |session| Active::NeedsYou {
                session,
                need: need.clone(),
            };
            sessions.into_iter().map(one).collect()
        });

        let mut at_work = Vec::new();
        let mut waits = Vec::new();
        for work in overview.in_progress.into_iter().chain(overview.waiting) {
            let (sessions, item) = match work {
                Work::Session(session) => (vec![session], None),
                Work::Item { item, workers } if workers.is_empty() => {
                    (self.session_of(item).into_iter().collect(), Some(item))
                }
                Work::Item { item, workers } => (workers, Some(item)),
            };
            let on = item.and_then(|item| match item.state() {
                ItemState::Waiting { on } => Some((on.as_str(), item.since())),
                _ => None,
            });
            for session in sessions {
                if session.state.is_running() {
                    at_work.push((session.since, Active::AtWork(session)));
                } else if let Some((on, since)) = on {
                    let on = Some(on);
                    waits.push((since, Active::Waits { session, on }));
                } else if session.state.waits_until(now).is_some() {
                    waits.push((session.since, Active::Waits { session, on: None }));
                }
            }
        }
        at_work.sort_by_key(|(since, _)| *since);
        waits.sort_by_key(|(since, _)| *since);
        let others = at_work.into_iter().chain(waits).map(|(_, active)| active);

        let mut seen = HashSet::new();
        needs
            .chain(others)
            .filter(|active| !active.session().archived && seen.insert(active.session().id))
            .collect()
    }
}

/// How much a bot does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// How many items it has finished.
    pub done: usize,
    pub in_progress: usize,
    /// What its sessions have used on one day, without what came from a cache.
    pub tokens: u64,
}

impl Workbench {
    /// What a bot has done in all its spaces.
    pub fn tally(&self, bot: BotId, day: Date) -> Tally {
        let items = |state: ItemState| {
            let items = self.items.iter().filter(|item| item.owner.bot == bot);
            items.filter(|item| *item.state() == state).count()
        };
        let sessions = self.sessions.iter();
        let sessions = sessions.filter(|session| session.bot() == Some(bot));
        Tally {
            done: items(ItemState::Done),
            in_progress: items(ItemState::InProgress),
            tokens: sessions.map(|session| session.spent.on(day)).sum(),
        }
    }

    /// What the user has decided from `since` on, the newest first.
    pub fn decided(&self, since: Timestamp) -> Vec<Decided<'_>> {
        let decided = self.items.iter().flat_map(Item::decided);
        let mut decided: Vec<_> = decided.filter(|it| it.at >= since).collect();
        decided.sort_by_key(|it| std::cmp::Reverse(it.at));
        decided
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{
        AgentChoice, AgentId, Decision, Dialog, Extent, Item, Landing, LandingState, Outcome,
        Portrait, Role, SessionId, SessionState, Space,
    };

    const BOT: u128 = 1;

    fn id<T: From<Uuid>>(n: u128) -> T {
        Uuid::from_u128(n).into()
    }

    fn at(minute: i64) -> Timestamp {
        Timestamp::from_second(60 * minute).unwrap()
    }

    /// A session that came into its state at the minute that is also its id.
    fn session(n: u128, role: Role, state: SessionState) -> Session {
        let agent = AgentChoice {
            agent: AgentId("pi".into()),
            selection: Default::default(),
        };
        Session {
            state,
            ..Session::new(id(n), role, agent, at(n as i64))
        }
    }

    fn space(bot: u128) -> Space {
        Space::without_project(id(bot))
    }

    fn home(n: u128, state: SessionState) -> Session {
        session(n, Role::Home(space(BOT)), state)
    }

    fn worker(n: u128, item: Option<u128>, state: SessionState) -> Session {
        let role = Role::Worker {
            space: space(BOT),
            item: item.map(id),
            parent: None,
        };
        session(n, role, state)
    }

    fn item(n: u128) -> Item {
        let mut item = Item::new(
            id(n),
            n as u32,
            String::new(),
            String::new(),
            space(BOT),
            at(0),
        );
        item.proceed(at(1)).unwrap();
        item
    }

    fn question() -> Decision {
        Decision {
            question: "Merge now?".into(),
            ..Decision::default()
        }
    }

    const IDLE: SessionState = SessionState::Idle(Some(Outcome::Completed));

    fn limited() -> SessionState {
        SessionState::Idle(Some(Outcome::Failed {
            reason: "429".into(),
            retry_at: Some(at(900)),
        }))
    }

    /// The ids of those who need the user, who work and who wait.
    fn listed(workbench: &Workbench) -> [Vec<u128>; 3] {
        let mut lists = <[Vec<u128>; 3]>::default();
        let mut last = 0;
        for active in workbench.active(at(500)) {
            let nth = match active {
                Active::NeedsYou { .. } => 0,
                Active::AtWork(_) => 1,
                Active::Waits { .. } => 2,
            };
            assert!(nth >= last, "the groups follow each other");
            last = nth;
            lists[nth].push(Uuid::from(active.session().id).as_u128());
        }
        lists
    }

    #[test]
    fn whoever_needs_the_user_comes_first_and_the_oldest_of_each_kind() {
        let workbench = Workbench {
            sessions: vec![
                session(14, Role::Direct, SessionState::Working),
                session(13, Role::Direct, SessionState::Working),
                session(12, Role::Direct, limited()),
                session(11, Role::Direct, limited()),
                session(16, Role::Direct, SessionState::Asking(Dialog::Approval)),
                session(15, Role::Direct, SessionState::Asking(Dialog::Question)),
                session(10, Role::Direct, IDLE),
            ],
            ..Workbench::default()
        };
        let expected = [vec![15, 16], vec![13, 14], vec![11, 12]];
        assert_eq!(listed(&workbench), expected);
    }

    #[test]
    fn a_question_about_an_item_stands_where_it_was_asked() {
        let mut asked = item(2);
        asked.ask(question(), at(30)).unwrap();
        asked.asker = Some(id::<SessionId>(20));
        let mut workbench = Workbench {
            sessions: vec![
                home(20, SessionState::Working),
                worker(21, Some(2), SessionState::Working),
            ],
            items: vec![asked],
            ..Workbench::default()
        };
        // Whoever asked goes on, but the user is what matters.
        assert_eq!(listed(&workbench), [vec![20], vec![21], vec![]]);

        // Without that session, the question stands where the item is worked on.
        workbench.items[0].asker = Some(id(99));
        assert_eq!(listed(&workbench), [vec![21], vec![20], vec![]]);
    }

    #[test]
    fn an_item_that_waits_stands_where_it_was_worked_on_last_unless_somebody_works() {
        let mut waiting = item(2);
        waiting.wait("CI to pass".into(), at(30)).unwrap();
        let mut workbench = Workbench {
            sessions: vec![home(20, IDLE), worker(21, Some(2), IDLE)],
            items: vec![waiting],
            ..Workbench::default()
        };
        let active = workbench.active(at(500));
        let [Active::Waits { session, on }] = &active[..] else {
            panic!("{active:?}");
        };
        assert_eq!((session.id, *on), (id(21), Some("CI to pass")));

        workbench.sessions[1].state = SessionState::Working;
        assert_eq!(listed(&workbench), [vec![], vec![21], vec![]]);
        workbench.sessions.pop();
        assert_eq!(listed(&workbench), [vec![], vec![], vec![20]]);
    }

    #[test]
    fn workers_that_were_cut_off_or_left_changes_each_need_the_user() {
        let interrupted = SessionState::Stopped { interrupted: true };
        let mut done = worker(23, None, IDLE);
        done.verdict = Some(crate::Verdict::Succeeded);
        done.landing = Some(Landing {
            state: LandingState::Undecided,
            ..Landing::new(Extent::default(), at(23))
        });
        let workbench = Workbench {
            bots: vec![crate::Bot {
                id: id(BOT),
                name: "Ada".into(),
                position: String::new(),
                job: String::new(),
                portrait: Portrait::for_new_bot(None, &[]),
                agent: done.agent.clone(),
                mode: None,
                permission: Default::default(),
                paused: false,
                paused_in: Default::default(),
                browser: false,
                template: None,
            }],
            sessions: vec![
                worker(21, None, interrupted.clone()),
                worker(22, None, interrupted),
                done,
            ],
            ..Workbench::default()
        };
        assert_eq!(listed(&workbench), [vec![21, 22, 23], vec![], vec![]]);
    }

    #[test]
    fn a_bot_is_told_what_it_did_and_not_what_others_did() {
        let day = Date::constant(2026, 12, 23);
        let usage = crate::Usage {
            input: 1000,
            output: 200,
            ..crate::Usage::default()
        };
        let mut sessions = [
            home(20, IDLE),
            worker(21, None, IDLE),
            worker(22, None, IDLE),
        ];
        sessions.iter_mut().for_each(|it| it.spent.add(day, &usage));
        sessions[2].role = Role::Direct;
        let [mut done, mut going, mut of_another] = [item(2), item(3), item(4)];
        done.finish(0, at(3)).unwrap();
        of_another.hand_to(space(9)).unwrap();
        // It counts in whatever project it was.
        let in_project = Space {
            project: Some(id(7)),
            ..space(BOT)
        };
        sessions[1].role = Role::Home(in_project);
        going.hand_to(in_project).unwrap();
        let workbench = Workbench {
            sessions: sessions.into(),
            items: vec![done, going, of_another],
            ..Workbench::default()
        };
        let tally = Tally {
            done: 1,
            in_progress: 1,
            tokens: 2400,
        };
        assert_eq!(workbench.tally(id(BOT), day), tally);
        let next_day = workbench.tally(id(BOT), day.tomorrow().unwrap());
        assert_eq!(next_day.tokens, 0);
    }

    #[test]
    fn nobody_is_there_who_has_nothing_to_do() {
        let mut done = item(2);
        done.finish(0, at(3)).unwrap();
        let workbench = Workbench {
            sessions: vec![home(20, IDLE), worker(21, Some(2), IDLE)],
            items: vec![done, item(3)],
            ..Workbench::default()
        };
        assert_eq!(listed(&workbench), <[Vec<u128>; 3]>::default());
    }

    #[test]
    fn archived_sessions_are_excluded_from_active_but_kept_in_tally() {
        let day = Date::constant(2026, 12, 23);
        let usage = crate::Usage {
            input: 500,
            output: 100,
            ..crate::Usage::default()
        };
        let mut archived_worker = worker(21, Some(2), SessionState::Working);
        archived_worker.archived = true;
        archived_worker.spent.add(day, &usage);

        let mut archived_direct = session(22, Role::Direct, SessionState::Working);
        archived_direct.archived = true;

        let mut asked = item(2);
        asked.ask(question(), at(30)).unwrap();
        asked.asker = Some(id::<SessionId>(21));

        let workbench = Workbench {
            sessions: vec![home(20, IDLE), archived_worker, archived_direct],
            items: vec![asked],
            ..Workbench::default()
        };

        // Archived worker is excluded; the item's question falls back to the active Home.
        assert_eq!(listed(&workbench), [vec![20], vec![], vec![]]);
        assert_eq!(workbench.tally(id(BOT), day).tokens, 600);
    }
}
