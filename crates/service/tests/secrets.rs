//! Exhaustive search for a secret's text across everything a window, `mia mcp`, the database and
//! the log can see.

#[expect(dead_code, reason = "the tests of the engine need more of it")]
#[path = "../../engine/tests/engine/agent.rs"]
mod agent;

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use agent::{SCRIPTED, agents};
use jiff::Timestamp;
use log::{LevelFilter, Log, Metadata, Record};
use mia_bridge::MiaCall;
use mia_browser::Browser;
use mia_domain::*;
use mia_engine::{Engine, MemoryKeyring, World};
use mia_link::{Build, Called, Carrier, Windows, call_over};
use mia_models::{Helper, KeySource, Model, Protocol, Provider, Proxy, Runner, Settings};
use mia_service::Witness;
use mock_api::{Answer, Failure, MockApi};
use serde_json::json;
use uuid::Uuid;

const PROVIDER_SECRET_1: &str = "sk-QZQZ-provider-first-secret";
const PROVIDER_SECRET_2: &str = "sk-RWRW-provider-second-secret";
const AGENT_SECRET_1: &str = "tok-SXSX-agent-first-secret";
const AGENT_SECRET_2: &str = "tok-TYTY-agent-second-secret";

fn markers() -> [&'static str; 4] {
    ["QZQZ", "RWRW", "SXSX", "TYTY"]
}

fn assert_clean(where_seen: &str, text: &str) {
    for marker in markers() {
        assert!(
            !text.contains(marker),
            "{marker} appeared in {where_seen}: {text}"
        );
    }
}

struct Logged(Mutex<String>);

static LOGGED: Logged = Logged(Mutex::new(String::new()));

impl Log for Logged {
    fn enabled(&self, _: &Metadata) -> bool {
        true
    }

    fn log(&self, record: &Record) {
        let line = format!("{} {} {}\n", record.level(), record.target(), record.args());
        self.0.lock().unwrap().push_str(&line);
    }

    fn flush(&self) {}
}

struct RecordingCarrier {
    stream: UnixStream,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Carrier for RecordingCarrier {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        Read::read(&mut &self.stream, into)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        let count = Write::write(&mut &self.stream, bytes)?;
        self.written
            .lock()
            .unwrap()
            .extend_from_slice(&bytes[..count]);
        Ok(count)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(Some(reading))?;
        self.stream.set_write_timeout(writing)
    }

    fn hang_up(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    fn is_here(&self) -> bool {
        true
    }
}

fn files_in(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let entries = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap());
    entries
        .flat_map(|entry| {
            let path = entry.path();
            match entry.file_type().unwrap() {
                kind if kind.is_dir() => files_in(&path),
                kind if kind.is_file() => {
                    vec![(path.display().to_string(), fs::read(&path).unwrap())]
                }
                _ => vec![],
            }
        })
        .collect()
}

#[test]
fn a_secret_never_appears_in_what_a_window_the_debug_interface_the_database_or_the_log_can_see() {
    let _ = log::set_logger(&LOGGED);
    log::set_max_level(LevelFilter::Trace);

    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let run = root.path().join("run");
    let work = root.path().join("work");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&run).unwrap();
    fs::create_dir_all(&work).unwrap();
    let complaints = data.join("service.log");
    fs::write(&complaints, "service started\n").unwrap();

    let (agents, stage) = agents();
    let keyring = Arc::new(MemoryKeyring::new());
    let engine = Arc::new(
        Engine::start(World {
            data: data.clone(),
            run: run.clone(),
            program: "/mia".into(),
            agents,
            browser: Arc::new(Browser::new(data.join("browser"))),
            environment: std::env::vars_os().collect(),
            keyring: keyring.clone(),
            listens_in: true,
            clock: Box::new(Timestamp::now),
        })
        .unwrap(),
    );

    let witness = Witness::new(complaints);
    let build = Build::of_this_program().unwrap();
    let windows = Windows::admit(&run, build.clone(), |_| {}).unwrap();
    windows.show(Ok(engine.clone()));

    let (client_stream, server_stream) = UnixStream::pair().unwrap();
    let sent_to_window = Arc::<Mutex<Vec<u8>>>::default();
    windows
        .let_in(Arc::new(RecordingCarrier {
            stream: server_stream,
            written: sent_to_window.clone(),
        }))
        .unwrap();
    let Called::Service(caller) = call_over(
        Arc::new(RecordingCarrier {
            stream: client_stream,
            written: Arc::default(),
        }),
        &build,
    )
    .unwrap() else {
        panic!("the service did not answer");
    };
    let window = caller
        .open_window(|| Err(io::Error::other("no")), |_, _| {})
        .unwrap();
    let mut workbench_stream = window.workbench();
    let first = workbench_stream.next_blocking().unwrap().unwrap();
    witness.sees(&first);

    // 1. Provider secrets: entered, replaced, echoed back by a failing server, and used in drafts.
    let mock = MockApi::start();
    mock.offer([mock_api::Model::new("m-1")]);
    let mut home = Provider::new(
        Uuid::now_v7().into(),
        "Home",
        Protocol::OpenAiChat,
        format!("{}/v1", mock.url()),
    );
    home.key = KeySource::Keyring;
    home.proxy = Proxy::None;
    home.retries = 0;
    home.models = vec![Model::new("m-1")];
    let mut model_settings = Settings::default();
    model_settings.helpers.set(
        Helper::Title,
        Runner::Model {
            provider: home.id,
            model: "m-1".into(),
            options: BTreeMap::new(),
        },
    );
    model_settings.providers.push(home.clone());
    window
        .send(Command::Set {
            name: Settings::NAME.into(),
            value: serde_json::to_value(&model_settings).unwrap(),
        })
        .wait()
        .unwrap();

    window
        .store_key(home.clone(), Secret::new(PROVIDER_SECRET_1))
        .wait()
        .unwrap()
        .unwrap();
    mock.plain.push(Failure::new(
        401,
        format!("Rejected key {PROVIDER_SECRET_1}"),
    ));
    let test_err = window
        .test_model(
            home.clone(),
            Model::new("m-1"),
            BTreeMap::new(),
            Cancel::new(),
        )
        .wait()
        .unwrap()
        .unwrap_err();
    assert_clean("test_model error", &format!("{test_err} {test_err:?}"));

    window
        .store_key(home.clone(), Secret::new(PROVIDER_SECRET_2))
        .wait()
        .unwrap()
        .unwrap();
    assert_eq!(window.check_key(home.clone()).wait().unwrap(), Ok(()));
    let listed = window
        .list_models(home.clone(), Cancel::new())
        .wait()
        .unwrap()
        .unwrap();
    assert_clean("listed models", &format!("{listed:?}"));
    mock.plain.push(Answer::new().text("Clean title"));
    let draft = window
        .draft(Helper::Title, "Fix login".into())
        .wait()
        .unwrap();
    assert_clean("draft", &format!("{draft:?}"));

    // 2. Agent secret variables: entered, replaced, and used in a live session with listens_in.
    let agent = AgentId(SCRIPTED.into());
    window
        .send(Command::Set {
            name: AgentSettings::NAME.into(),
            value: json!({"agents": {SCRIPTED: {"environment": {"TOKEN": "Secret"}}}}),
        })
        .wait()
        .unwrap();
    window
        .store_variable(agent.clone(), "TOKEN".into(), Secret::new(AGENT_SECRET_1))
        .wait()
        .unwrap();
    window
        .store_variable(agent, "TOKEN".into(), Secret::new(AGENT_SECRET_2))
        .wait()
        .unwrap();

    window.send(ProjectCommand::Add(work)).wait().unwrap();
    let latest = loop {
        let state = workbench_stream.next_blocking().unwrap().unwrap();
        witness.sees(&state);
        if !state.projects.is_empty() {
            break state;
        }
    };
    let project = latest.projects[0].id;
    window
        .send(ProjectCommand::Trust {
            project,
            trusted: true,
        })
        .wait()
        .unwrap();
    let session: SessionId = Uuid::now_v7().into();
    window
        .send(SessionCommand::Start(NewSession {
            id: session,
            project,
            agent: AgentChoice {
                agent: AgentId(SCRIPTED.into()),
                selection: Selection::default(),
            },
            mode: None,
            permission: PermissionMode::Ask,
        }))
        .wait()
        .unwrap();
    let actor = stage.enter();
    assert_eq!(
        actor.environment,
        [("TOKEN".to_owned(), AGENT_SECRET_2.to_owned())]
    );
    window
        .send(SessionCommand::Say {
            session,
            words: "Hello".into(),
            steer: false,
        })
        .wait()
        .unwrap();
    assert_eq!(actor.begins(), "Hello");
    actor.says("Done.");
    actor.ends(Outcome::Completed);

    let mut session_news = window.session(session);
    loop {
        let news = session_news.next_blocking().unwrap();
        assert_clean(
            "window session news",
            &format!("{:?} {:?}", news.events, news.live),
        );
        if news.events.len() >= 3 {
            break;
        }
    }
    while let Some(Ok(now)) = engine.workbench().next_blocking().map(Ok::<_, ()>) {
        witness.sees(&now);
        assert_clean("window workbench", &format!("{now:?}"));
        if now
            .session(session)
            .is_some_and(|s| matches!(s.state, SessionState::Idle(Some(_))))
        {
            break;
        }
    }

    // Check every byte that went from the service towards the window.
    let wire_to_window = String::from_utf8_lossy(&sent_to_window.lock().unwrap()).into_owned();
    assert_clean("bytes sent from service to window", &wire_to_window);

    // Check everything `mia mcp` (`Witness`) can show.
    for call in [
        MiaCall::MiaState {
            at: None,
            limit: Some(1_000_000),
        },
        MiaCall::MiaState {
            at: Some("/settings".into()),
            limit: Some(1_000_000),
        },
        MiaCall::MiaLog {
            after: Some(0),
            limit: Some(1_000_000),
        },
        MiaCall::MiaTranscript {
            session: serde_json::to_string(&session)
                .unwrap()
                .trim_matches('"')
                .into(),
            before: None,
            entries: Some(1000),
            limit: Some(1_000_000),
        },
        MiaCall::MiaProtocol {
            session: serde_json::to_string(&session)
                .unwrap()
                .trim_matches('"')
                .into(),
            after: Some(0),
            limit: Some(1_000_000),
        },
    ] {
        let answer = serde_json::to_value(witness.answer(call, &engine)).unwrap();
        assert_ne!(answer["isError"], json!(true), "{answer}");
        assert_clean("mia mcp debug output", &answer.to_string());
    }

    // Flush and close cleanly, then scan every file in the database / data folder and the log.
    drop(session_news);
    drop(workbench_stream);
    drop(window);
    windows.goodbye();
    drop(actor);
    assert!(engine.quit(Duration::from_secs(10)));

    let files = files_in(&data);
    assert!(!files.is_empty());
    for (name, bytes) in files {
        assert_clean(&format!("file {name}"), &String::from_utf8_lossy(&bytes));
    }
    let logged = LOGGED.0.lock().unwrap();
    assert_clean("log output", &logged);
}
