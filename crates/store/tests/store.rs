use std::path::Path;

use jiff::{SignedDuration, Timestamp};
use mia_domain::*;
use mia_store::{Change, Error, Page, Store};
use serde_json::json;
use uuid::Uuid;

fn id<T: From<Uuid>>(n: u128) -> T {
    Uuid::from_u128(n).into()
}

/// Of bot 1, in project 1.
fn space() -> Space {
    Space {
        bot: id(1),
        project: Some(id(1)),
    }
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn save(folder: &Path, changes: &[Change]) {
    Store::open(folder).unwrap().0.save(changes).unwrap();
}

fn load(folder: &Path) -> Workbench {
    Store::open(folder).unwrap().1
}

fn claude() -> AgentChoice {
    AgentChoice {
        agent: AgentId("claude".into()),
        selection: Selection {
            model: Some("opus".into()),
            options: [
                ("effort".into(), OptionValue::Text("high".into())),
                ("fast".into(), OptionValue::Switch(true)),
                ("temperature".into(), OptionValue::Number(0.1)),
            ]
            .into(),
        },
    }
}

fn project() -> Project {
    Project {
        id: id(1),
        name: "解码器".into(),
        path: "/work/decoder".into(),
        trusted: true,
        lasting_logins: false,
        leftovers: Default::default(),
    }
}

fn bot(n: u128, name: &str) -> Bot {
    Bot {
        id: id(n),
        name: name.into(),
        position: "工程师".into(),
        job: "Keeps the decoder fast.".into(),
        portrait: Portrait::Drawn(Character::Animal(Animal::Owl)),
        agent: claude(),
        mode: Some(Mode::Terminal),
        permission: PermissionMode::AcceptEdits,
        paused: true,
        paused_in: [None, Some(id(1))].into(),
        browser: false,
        template: None,
    }
}

fn session(n: u128, state: SessionState) -> Session {
    let mut queue = Queue::default();
    queue.add(id(1), "Then commit it".into(), Some(id(1)));
    let usage = Usage {
        output: 700,
        ..Usage::default()
    };
    let mut spent = Spent::default();
    spent.add("2026-12-23".parse().unwrap(), &usage);
    let mut page_requests = PageRequests::default();
    let nas = Permit::Host { host: "nas".into() };
    page_requests.ask(Wish::Permit(nas.clone()), at("2026-12-23T10:00:00Z"));
    page_requests.decide(&nas, true);
    let login = Wish::Page {
        page: PageId(3),
        reason: Some("Sign in, please.".into()),
    };
    page_requests.ask(login, at("2026-12-23T10:01:00Z"));
    Session {
        id: id(n),
        role: Role::Worker {
            space: space(),
            item: Some(id(1)),
            parent: None,
        },
        title: "Fix the decoder".into(),
        project: Some(id(1)),
        agent: claude(),
        mode: Mode::Chat,
        permission: PermissionMode::FullAccess,
        native_id: Some("0199-abc".into()),
        state,
        since: at("2026-12-23T10:00:00Z"),
        queue,
        cause: Some(Cause {
            chain: id(1),
            hop: 2,
        }),
        verdict: Some(Verdict::Missing(NoReport::Withheld)),
        worktree: Some(Worktree {
            repository: "/work/decoder/.git".into(),
            path: "/data/worktrees/decoder/fix-1".into(),
            folder: "/data/worktrees/decoder/fix-1".into(),
            branch: "mia/fix-1".into(),
            start: CommitId("0199abc".into()),
            target: Some("main".into()),
            left_out: 2,
        }),
        landing: Some(Landing {
            state: LandingState::Decided(Fate::Proposed),
            pull_request: Some(PullRequest {
                number: 12,
                url: "https://github.com/ashes/decoder/pull/12".into(),
                base: "main".into(),
                state: PullRequestState::Open,
                head: CommitId("0199abc".into()),
                checks: Checks::Failing(vec!["test".into()]),
                review: Reviewed::Wanted,
            }),
            ..Landing::new(Extent::default(), at("2026-12-23T10:00:00Z"))
        }),
        spent,
        page_requests,
        wish: Some(WishedMission {
            formation: Formation::Swarm,
            team: Some(id(1)),
        }),
        limited_until: Some(at("2026-12-23T15:00:00Z")),
        setbacks: 1,
        finished: Some(at("2026-12-23T10:30:00Z")),
        portrait: Some(Portrait::for_new_bot(None, &[])),
        position: Some("Engineer".into()),
        template: Some("builder".into()),
        archived: true,
    }
}

fn item(n: u128, number: u32) -> Item {
    Item::new(
        id(n),
        number,
        "Fix the decoder".into(),
        "tests pass".into(),
        space(),
        at("2026-12-23T10:00:00Z"),
    )
}

fn post(n: u64, mission: u128) -> Post {
    Post {
        id: MessageId(n),
        mission: id(mission),
        from: Speaker::User,
        words: Words {
            text: "哪一种？".into(),
            pictures: vec![id(1)],
            wish: None,
        },
        wakes: vec![Party::Worker(id(1))],
        item: Some(id(1)),
        answers: Some(MessageId(8)),
        at: at("2026-12-23T10:03:00Z"),
        hop: 2,
    }
}

fn mission(n: u128) -> Mission {
    let began = at("2026-12-23T10:00:00Z");
    let translate = CustomDuty {
        id: id(1),
        name: "translate".into(),
        text: "Say it in every language.".into(),
        manner: Manner::Changes,
    };
    let terms = Terms {
        goal: id(1),
        formation: Formation::Orchestrator,
        limits: MissionLimits::default(),
        duties: vec![translate],
        team: Some(Team {
            id: id(1),
            name: "Every day".into(),
            rows: vec![TeamRow {
                duty: Duty::Custom(id(1)),
                entries: vec![Who::Agent(claude()).into(), Who::AsTheBot.into()],
                elsewhere: false,
            }],
        }),
        brief: None,
        script: None,
        args: Default::default(),
        permission: None,
    };
    let worktree = session(1, SessionState::Unknown).worktree.unwrap();
    let mut mission = Mission::new(id(n), space(), id(10), terms, worktree, began);
    mission.members.push(Member {
        session: id(1),
        duty: Duty::Custom(id(1)),
        portrait: Portrait::for_new_bot(None, &[]),
        takes_over: Some(id(2)),
        appointment: Appointment {
            bot: Some(id(3)),
            instead_of: vec![
                (Who::AsTheBot, WhyNot::Limited(began)),
                (Who::Bot(id(2)), WhyNot::CannotStart(Obstacle::NotTrusted)),
            ],
            shares: Some(InCommon::Agent),
        },
    });
    mission.use_tokens(id(1), &Usage::default());
    mission.begin_turn(began);
    mission.fall_silent(began);
    mission.has_read(Party::Worker(id(1)), MessageId(8));
    mission.stop(at("2026-12-23T10:05:00Z"));
    mission.landing = Some(id(1));
    mission
}

/// One that a script leads, which has come to a call that has failed.
fn workflow(n: u128) -> Mission {
    let began = at("2026-12-23T10:00:00Z");
    let worktree = mission(n).worktree;
    let mut mission = Mission::new(id(n), space(), id(10), proposal(n).terms, worktree, began);
    let job = ScriptJob {
        prompt: "Name the files.".into(),
        duty: "explore".into(),
        schema: serde_json::from_value(json!({"type": "array"})).unwrap(),
        name: Some("Eva".into()),
        entry: None,
    };
    let mut call = ScriptCall::new("1.2.1".into(), Some("Find".into()), job);
    call.member = Some(id(1));
    call.miss();
    let mut open = call.clone();
    call.state = CallState::Over(Err("no tokens left".into()));
    open.state = CallState::Unjoined(json!(["a.txt", 0.3]));
    let workflow = mission.workflow.as_mut().expect("a script leads it");
    workflow.phases = vec!["Find".into()];
    workflow.log = vec![ScriptLine {
        phase: None,
        text: "Three files".into(),
    }];
    workflow.calls = vec![call, open];
    workflow.has_run(1);
    let position = Some(ScriptPosition { line: 3, column: 5 });
    let fault = ScriptFault::AgentFailed {
        place: "1.2.1".into(),
        why: "no tokens left".into(),
    };
    mission.fail(ScriptError { position, fault }, began);
    mission
}

/// A gate with work that a reviewer has found something wrong with.
fn judged() -> Gate {
    let now = at("2026-12-23T10:05:00Z");
    let place = FaultPlace {
        file: "src/解码.rs".into(),
        line: Some(12),
    };
    let fault = Fault {
        text: "Fails for an empty frame".into(),
        place: Some(place),
    };
    let judgement = Judgement {
        checked: "Ran the tests".into(),
        faults: vec![fault],
        requirements: vec![Finding {
            is_met: false,
            how: "`bench`".into(),
        }],
        at: now,
    };
    let mut gate = Gate::new([Duty::Review]);
    gate.hand_in(id(1), "It is done".into(), now);
    gate.identify(HandedIn {
        commit: CommitId("0199abc".into()),
        tree: "77aa".into(),
    });
    gate.ask(id(2), Duty::Review).unwrap();
    gate.judge(id(2), judgement).unwrap();
    gate.give_back();
    gate.begin_anew();
    gate
}

fn proposal(n: u128) -> Proposal {
    let terms = Terms {
        formation: Formation::Workflow,
        brief: Some(Brief {
            requirements: vec![Requirement {
                text: "Quick".into(),
                check: "`bench`".into(),
            }],
            off_limits: vec!["The API".into()],
        }),
        script: Some("print(\"\u{0}✓\")".into()),
        args: [("least".into(), json!(0.1))].into_iter().collect(),
        permission: None,
        ..mission(n).terms
    };
    Proposal {
        id: id(n),
        space: space(),
        session: id(1),
        terms,
        hurdle: Some(Hurdle::NoAuthor),
        since: at("2026-12-23T10:00:00.123456789Z"),
    }
}

fn message(n: u64) -> Message {
    Message {
        id: MessageId(n),
        chain: id(1),
        hop: 1,
        from: Party::Bot(space()),
        to: Party::Worker(id(2)),
        kind: Kind::Reply {
            to: MessageId(7),
            automatic: true,
        },
        text: "It's \"done\"\n\u{0}✓".into(),
        item: Some(id(1)),
        sent_at: at("2026-12-23T10:00:00.123456789Z"),
        delivery: Delivery::HandedOver,
    }
}

fn automation() -> Automation {
    let plan = Plan {
        name: "Morning".into(),
        wake: Wake::At {
            schedule: Schedule::Cron("0 9 * * 1-5".parse().unwrap()),
            grace: SignedDuration::from_hours(12),
        },
        instructions: "Look at the open pull requests.".into(),
        run_in: RunIn::NewSession,
        precheck: Some(Precheck {
            command: "test -e go".into(),
            project: id(1),
        }),
    };
    let created = at("2026-12-23T01:00:00Z");
    let mut automation = Automation::new(id(1), space(), plan, Planner::Bot, created);
    let failure = Failure::NotStarted(Obstacle::NotInstalled("claude".into()));
    automation.run = Some(run(
        "2026-12-24T09:00:00Z",
        RunResult::Failed(failure.clone()),
    ));
    automation.fail(failure, None, at("2026-12-24T09:00:01Z"));
    automation
}

/// Waits for events, and has seen one.
fn watching() -> Automation {
    let watch = Watch {
        project: id(1),
        events: EventKind::ALL.into(),
        label: Some("mia".into()),
        number: Some(12),
    };
    let mut automation = automation();
    automation.id = id(2);
    automation.plan.wake = Wake::On(watch);
    automation.settled = at("2026-12-24T09:00:00Z");
    automation.seen = [("PRR_1".into(), at("2026-12-24T09:30:00Z"))].into();
    automation
}

fn run(at: &str, result: RunResult) -> Run {
    Run {
        result,
        ..Run::new(id(1), at.parse().unwrap())
    }
}

#[test]
fn a_new_folder_holds_nothing() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(
        load(&folder.path().join("not/there/yet")),
        Workbench::default()
    );
}

#[test]
fn everything_saved_is_there_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let mut asking = item(1, 1);
    let decision = Decision {
        question: "Merge now?".into(),
        answers: vec![Answer {
            text: "Merge".into(),
            detail: Some("Into main".into()),
            recommended: true,
        }],
        several: false,
        changes_of: None,
    };
    asking.ask(decision, at("2026-12-23T10:05:00Z")).unwrap();
    asking.asker = Some(id(1));
    let mut planned = item(2, 2);
    let mut part = Part::new(id(1), vec![id(1)], ["src/解码".into()], judged()).unwrap();
    part.note_joined(id(1), vec!["src/解码/lib.rs".into()]);
    part.left_open = true;
    planned.part = Some(part);
    let mut chain = Chain::new(id(1));
    let mut sent = message(8);
    sent.kind = Kind::Question;
    chain.admit(&sent, &Limits::default()).unwrap();
    chain.begin_turn(0, &Limits::default(), sent.sent_at);
    let failed = SessionState::Idle(Some(Outcome::Failed {
        reason: "429".into(),
        retry_at: Some(at("2026-12-23T18:00:00Z")),
    }));
    let state = Workbench {
        projects: vec![project()],
        bots: vec![bot(2, "Reviewer"), bot(1, "Builder")],
        sessions: vec![session(1, failed), session(2, SessionState::Working)],
        items: vec![asking, planned],
        chains: vec![chain].into(),
        messages: vec![message(8), message(9)].into(),
        posts: vec![post(10, 1), post(11, 2)].into(),
        automations: vec![automation(), watching()],
        missions: vec![mission(1), workflow(2)],
        proposals: vec![proposal(1), proposal(2)],
        settings: [
            ("limits".into(), json!({ "hops": 12 })),
            ("theme".into(), json!("dark")),
        ]
        .into(),
    };

    let mut changes = Vec::new();
    changes.extend(state.projects.iter().map(Change::Project));
    changes.extend(state.bots.iter().map(Change::Bot));
    changes.extend(state.sessions.iter().map(Change::Session));
    changes.extend(state.items.iter().map(Change::Item));
    changes.extend(state.chains.iter().map(Change::Chain));
    changes.extend(state.messages.iter().map(Change::Message));
    changes.extend(state.automations.iter().map(Change::Automation));
    changes.extend(state.missions.iter().map(Change::Mission));
    changes.extend(state.posts.iter().map(Change::Post));
    changes.extend(state.proposals.iter().map(Change::Proposal));
    changes.extend(
        state
            .settings
            .iter()
            .map(|(name, value)| Change::Setting(name, value)),
    );
    save(folder.path(), &changes);

    assert_eq!(load(folder.path()), state);
}

#[test]
fn saving_again_replaces_an_entry_where_it_stands() {
    let folder = tempfile::tempdir().unwrap();
    let (mut first, second) = (bot(2, "Reviewer"), bot(1, "Builder"));
    let (dark, light) = (json!("dark"), json!("light"));
    save(
        folder.path(),
        &[
            Change::Bot(&first),
            Change::Bot(&second),
            Change::Setting("theme", &dark),
        ],
    );
    first.name = "Critic".into();
    save(
        folder.path(),
        &[Change::Bot(&first), Change::Setting("theme", &light)],
    );

    let state = load(folder.path());
    assert_eq!(state.bots, [first, second]);
    assert_eq!(state.settings, [("theme".into(), light)].into());
}

#[test]
fn what_is_deleted_takes_only_its_own_history_along() {
    let folder = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    let kept = session(2, SessionState::Unknown);
    let other = watching();
    let run = |automation| Run {
        automation,
        ..run("2026-12-23T09:00:00Z", RunResult::Missed)
    };
    store
        .save(&[
            Change::Project(&project()),
            Change::Bot(&bot(1, "Builder")),
            Change::Session(&session(1, SessionState::Unknown)),
            Change::Session(&kept),
            Change::Event(id(1), &json!("gone")),
            Change::Event(id(2), &json!("kept")),
            Change::Automation(&automation()),
            Change::Automation(&other),
            Change::Mission(&mission(1)),
            Change::Mission(&mission(2)),
            Change::Post(&post(1, 1)),
            Change::Post(&post(2, 2)),
            Change::Proposal(&proposal(1)),
            Change::Proposal(&proposal(2)),
            Change::Run(&run(id(1))),
            Change::Run(&run(id(2))),
        ])
        .unwrap();
    store
        .save(&[
            Change::DeleteProject(id(1)),
            Change::DeleteBot(id(1)),
            Change::DeleteSession(id(1)),
            Change::DeleteAutomation(id(1)),
            Change::DeleteMission(id(1)),
            Change::DeleteProposal(id(1)),
        ])
        .unwrap();

    assert_eq!(
        store.transcript(id(1), None, 9).unwrap().events,
        [json!(null); 0]
    );
    assert_eq!(store.transcript(id(2), None, 9).unwrap().events, ["kept"]);
    assert_eq!(store.runs(id(1), 9).unwrap(), []);
    assert_eq!(store.runs(id(2), 9).unwrap(), [run(id(2))]);
    drop(store);
    let expected = Workbench {
        sessions: vec![kept],
        automations: vec![other],
        missions: vec![mission(2)],
        posts: vec![post(2, 2)].into(),
        proposals: vec![proposal(2)],
        ..Workbench::default()
    };
    assert_eq!(load(folder.path()), expected);
}

#[test]
fn a_transcript_is_read_page_by_page_from_its_end() {
    let folder = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    let mut talking = session(1, SessionState::Working);
    store
        .save(&[
            Change::Session(&talking),
            Change::Session(&session(2, SessionState::Working)),
        ])
        .unwrap();
    // Two sessions that write at the same time do not mix.
    for n in 1..=6 {
        let (event, noise) = (json!({ "text": n }), json!("noise"));
        store
            .save(&[Change::Event(id(1), &event), Change::Event(id(2), &noise)])
            .unwrap();
    }
    talking.state = SessionState::Idle(None);
    store.save(&[Change::Session(&talking)]).unwrap();
    drop(store);

    let (mut store, _) = Store::open(folder.path()).unwrap();
    let texts = |page: &Page| -> Vec<i64> {
        let text = |event: &serde_json::Value| event["text"].as_i64().unwrap();
        page.events.iter().map(text).collect()
    };
    let last = store.transcript(id(1), None, 4).unwrap();
    assert_eq!(texts(&last), [3, 4, 5, 6]);
    // What is said meanwhile does not move the pages before it.
    store
        .save(&[Change::Event(id(1), &json!({ "text": 7 }))])
        .unwrap();
    let first = store.transcript(id(1), last.earlier, 4).unwrap();
    assert_eq!(texts(&first), [1, 2]);
    assert_eq!(first.earlier, None);

    let whole = store.transcript(id(1), None, 7).unwrap();
    assert_eq!((whole.events.len(), whole.earlier), (7, None));
}

#[test]
fn an_event_needs_a_session() {
    let folder = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    assert!(store.save(&[Change::Event(id(1), &json!("lost"))]).is_err());
}

#[test]
fn the_last_runs_of_an_automation_come_newest_first() {
    let folder = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    let run = |second, result| run(&format!("2026-12-23T09:00:{second}Z"), result);
    let failed = RunResult::Failed(Failure::Precheck("no such program".into()));
    store.save(&[Change::Automation(&automation())]).unwrap();
    for run in [
        run("01", RunResult::Missed),
        run("02", RunResult::Skipped),
        run("02.5", RunResult::Started(id(1))),
        run("02.5", failed.clone()),
    ] {
        store.save(&[Change::Run(&run)]).unwrap();
    }
    assert_eq!(
        store.runs(id(1), 2).unwrap(),
        [run("02.5", failed), run("02", RunResult::Skipped)]
    );
}

#[test]
fn a_save_happens_completely_or_not_at_all() {
    let folder = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    store.save(&[Change::Item(&item(1, 12))]).unwrap();
    let same_number = item(2, 12);
    let failed = store.save(&[
        Change::Message(&message(1)),
        Change::Chain(&Chain::new(id(1))),
        Change::Item(&same_number),
    ]);
    assert!(failed.is_err());
    // The store stays usable.
    store.save(&[Change::Message(&message(2))]).unwrap();
    drop(store);

    let expected = Workbench {
        items: vec![item(1, 12)],
        messages: vec![message(2)].into(),
        ..Workbench::default()
    };
    assert_eq!(load(folder.path()), expected);
}

#[test]
fn numbers_count_up_and_are_never_used_twice() {
    let folder = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    assert_eq!((store.next_item_number(), store.next_item_number()), (1, 2));
    assert_eq!(store.next_message_id(), MessageId(1));
    assert_eq!(store.next_message_id(), MessageId(2));
    store
        .save(&[Change::Item(&item(1, 2)), Change::Message(&message(2))])
        .unwrap();
    drop(store);

    let (mut store, _) = Store::open(folder.path()).unwrap();
    assert_eq!(store.next_item_number(), 3);
    assert_eq!(store.next_message_id(), MessageId(3));
    let (mission, post) = (mission(1), post(3, 1));
    store
        .save(&[Change::Mission(&mission), Change::Post(&post)])
        .unwrap();
    drop(store);
    let (mut store, _) = Store::open(folder.path()).unwrap();
    assert_eq!(store.next_message_id(), MessageId(4));
}

#[test]
fn a_value_that_could_not_be_read_again_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let mut broken = bot(1, "Builder");
    let not_a_number = OptionValue::Number(f64::NAN);
    broken
        .agent
        .selection
        .options
        .insert("temperature".into(), not_a_number);
    let (mut store, _) = Store::open(folder.path()).unwrap();
    let refused = store.save(&[Change::Bot(&broken)]);
    assert!(matches!(refused, Err(Error::Unstorable(_))), "{refused:?}");
    drop(store);
    assert_eq!(load(folder.path()), Workbench::default());
}
