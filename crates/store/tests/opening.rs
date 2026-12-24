//! What happens to a database that was left behind by a crash, by another version or by damage.

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use jiff::SignedDuration;
use mia_domain::*;
use mia_store::{Change, Error, Store};
use rusqlite::Connection;
use serde_json::json;
use uuid::Uuid;

const CRASHING: &str = "MIA_TEST_CRASHING_FOLDER";

fn project(name: &str) -> Project {
    Project {
        id: Uuid::from_u128(1).into(),
        name: name.into(),
        path: "/work".into(),
        trusted: false,
        lasting_logins: false,
    }
}

fn error(folder: &Path) -> Error {
    match Store::open(folder) {
        Ok((_, state)) => panic!("opened with {state:?}"),
        Err(error) => error,
    }
}

#[test]
fn only_one_mia_at_a_time_can_use_a_folder() {
    let folder = tempfile::tempdir().unwrap();
    let first = Store::open(folder.path()).unwrap();
    assert!(matches!(error(folder.path()), Error::InUse));
    drop(first);
    Store::open(folder.path()).unwrap();
}

#[test]
fn a_database_from_a_newer_mia_is_refused_and_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("mia.db");
    drop(Store::open(folder.path()).unwrap());
    let newer = Connection::open(&file).unwrap();
    newer.pragma_update(None, "user_version", 999).unwrap();
    drop(newer);

    let before = fs::read(&file).unwrap();
    let refused = error(folder.path());
    assert!(
        matches!(refused, Error::Newer { found: 999, .. }),
        "{refused:?}"
    );
    assert!(fs::read(&file).unwrap() == before, "the file has changed");
}

#[test]
fn a_database_in_the_first_format_still_opens() {
    let folder = tempfile::tempdir().unwrap();
    let old = Connection::open(folder.path().join("mia.db")).unwrap();
    old.execute_batch(include_str!("../src/schema/1.sql"))
        .unwrap();
    old.execute_batch(include_str!("format-1.sql")).unwrap();
    old.pragma_update(None, "user_version", 1).unwrap();
    drop(old);

    let (mut store, state) = Store::open(folder.path()).unwrap();
    assert_eq!(state.projects[0].name, "解码器");
    assert_eq!(state.bots[0].mode, Some(Mode::Terminal));
    let portraits: Vec<_> = state.bots.iter().map(|bot| bot.portrait).collect();
    let person = |person| Portrait::Drawn(Character::Person(person));
    assert_eq!(
        portraits,
        [person(Person::Headphones), person(Person::Star)]
    );
    let failed = Outcome::Failed {
        reason: "429".into(),
        retry_at: None,
    };
    assert_eq!(state.sessions[0].state, SessionState::Idle(Some(failed)));
    assert!(matches!(state.items[0].state(), ItemState::NeedsYou(_)));
    assert_eq!(state.chains[0].paused(), Some(Limit::Turns));
    assert_eq!(state.messages[0].delivery, Delivery::HandedOver);
    assert_eq!(state.settings["limits"], json!({ "hops": 12 }));
    let automation = &state.automations[0];
    let expected = Wake::At {
        schedule: Schedule::Cron("0 9 * * 1-5".parse().unwrap()),
        grace: SignedDuration::from_hours(12),
    };
    assert_eq!(automation.plan.wake, expected);
    assert_eq!(automation.settled, "2026-12-23T01:00:00Z".parse().unwrap());
    // Its precheck cannot be kept, and without that it must not run.
    assert_eq!(
        (&automation.plan.precheck, automation.paused),
        (&None, true)
    );
    let results: Vec<_> = store.runs(automation.id, 9).unwrap();
    let results: Vec<_> = results.into_iter().map(|run| run.result).collect();
    let failure = Failure::Precheck("no \"go\"".into());
    let started = RunResult::Started(state.sessions[0].id);
    assert_eq!(results, [RunResult::Failed(failure), started]);
    let transcript = store.transcript(state.sessions[0].id, None, 9).unwrap();
    assert_eq!(transcript.events, [json!({ "text": "hello" })]);
    assert_eq!(store.next_item_number(), 13);
    assert_eq!(store.next_message_id(), MessageId(9));
}

#[test]
fn a_damaged_database_is_reported_and_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("mia.db");
    let (mut store, _) = Store::open(folder.path()).unwrap();
    let long = project(&"name ".repeat(20_000));
    store.save(&[Change::Project(&long)]).unwrap();
    drop(store);
    let whole = fs::read(&file).unwrap();

    let mut overwritten = whole.clone();
    overwritten[4096..].fill(b'x');
    let mut unreadable = whole.clone();
    let name = unreadable
        .windows(6)
        .position(|bytes| bytes == b"\"name\"")
        .unwrap();
    unreadable[name + 1] = b'N';
    for (case, bytes) in [
        ("another kind of file", b"Dear diary, ".repeat(1000)),
        ("cut short", whole[..whole.len() / 2].to_vec()),
        ("overwritten", overwritten),
        ("an entry that makes no sense", unreadable),
    ] {
        fs::write(&file, &bytes).unwrap();
        let refused = error(folder.path());
        assert!(matches!(refused, Error::Damaged(_)), "{case}: {refused:?}");
        assert!(fs::read(&file).unwrap() == bytes, "{case}: has changed");
    }
}

/// The program that the next test kills. It counts up a project's name together with a message
/// and an event.
#[test]
#[ignore = "never ends by itself"]
fn write_until_killed() {
    let folder = std::env::var_os(CRASHING).unwrap();
    let (mut store, _) = Store::open(folder.as_ref()).unwrap();
    let agent = AgentChoice {
        agent: AgentId("pi".into()),
        selection: Selection::default(),
    };
    let id = Uuid::from_u128(1).into();
    let session = Session::new(id, Role::Direct, agent, jiff::Timestamp::UNIX_EPOCH);
    store.save(&[Change::Session(&session)]).unwrap();
    loop {
        let id = store.next_message_id();
        let message = Message {
            id,
            chain: Uuid::from_u128(1).into(),
            hop: 0,
            from: Party::Bot(Uuid::from_u128(1).into()),
            to: Party::Bot(Uuid::from_u128(2).into()),
            kind: Kind::Note,
            text: "x".repeat(8192),
            item: None,
            sent_at: jiff::Timestamp::UNIX_EPOCH,
            delivery: Delivery::Waiting,
        };
        store
            .save(&[
                Change::Message(&message),
                Change::Project(&project(&id.0.to_string())),
                Change::Event(session.id, &json!(id.0)),
            ])
            .unwrap();
        // Only now may anyone act on it.
        println!("{}", id.0);
    }
}

#[test]
fn a_crash_loses_nothing_that_was_saved_and_leaves_nothing_half_done() {
    let folder = tempfile::tempdir().unwrap();
    let mut saved_before = 0;
    for _ in 0..3 {
        let output = folder.path().join("output");
        let mut program = Command::new(std::env::current_exe().unwrap())
            .args(["write_until_killed", "--exact", "--ignored", "--nocapture"])
            .env(CRASHING, folder.path())
            .stdout(fs::File::create(&output).unwrap())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let last_acted_on = || -> u64 {
            let output = fs::read_to_string(&output).unwrap();
            let complete = output.rsplit_once('\n').map_or("", |(lines, _)| lines);
            let numbers = complete.lines().filter_map(|line| line.parse().ok());
            numbers.max().unwrap_or(0)
        };
        let start = Instant::now();
        while last_acted_on() < saved_before + 10 {
            assert!(start.elapsed() < Duration::from_secs(60), "it never wrote");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(matches!(error(folder.path()), Error::InUse));
        program.kill().unwrap();
        program.wait().unwrap();

        let (store, state) = Store::open(folder.path()).unwrap();
        let count = state.messages.len() as u64;
        assert!(count >= last_acted_on(), "a saved message is lost");
        assert_eq!(state.messages.last().unwrap().id, MessageId(count));
        assert_eq!(state.projects, [project(&count.to_string())]);
        let session = state.sessions[0].id;
        let transcript = store.transcript(session, None, u32::MAX).unwrap();
        assert_eq!(transcript.events.len() as u64, count);
        saved_before = count;
    }
}
