//! Where keys come from, and that they get nowhere else.

mod common;

use std::{
    fs,
    io::{BufRead as _, BufReader, Write as _},
    path::Path,
    process::{Child, Command, Stdio},
    sync::Mutex,
    thread,
    time::Duration,
};

use common::{PROTOCOLS, ask, id, provider, run_in, this_program};
use log::{LevelFilter, Log, Metadata, Record};
use mia_models::{CallError, Cancel, Field, KeySource, Protocol, Provider, Proxy, Settings};
use mia_store::{Change, Store};
use mock_api::{Failure, MockApi};

/// Any few letters of it are enough to recognise it.
const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";

fn reveals_the_key(text: &str) -> bool {
    text.contains("QZQZ")
}

#[test]
fn a_key_is_read_from_the_variable_with_the_given_name() {
    let mut program = this_program();
    program.env("MIA_TEST_KEY", format!(" {KEY}\n"));
    program.env("MIA_TEST_EMPTY", "");
    program.env("MIA_TEST_ODD", "sk-ключ");
    run_in(&mut program, "ask_with_a_key_from_a_variable");
}

#[test]
#[ignore = "started by another test"]
fn ask_with_a_key_from_a_variable() {
    let mock = MockApi::start();
    let from = |name: &str| Provider {
        key: KeySource::Environment(name.into()),
        ..provider(&mock, Protocol::AnthropicMessages)
    };
    ask(&from("MIA_TEST_KEY")).unwrap();
    assert_eq!(from("MIA_TEST_KEY").check_key(), Ok(()));
    let headers = mock.plain.requests().remove(0).http.headers;
    assert_eq!(headers["x-api-key"], KEY);

    for (name, expected) in [
        (
            "MIA_TEST_EMPTY",
            CallError::MissingVariable("MIA_TEST_EMPTY".into()),
        ),
        (
            "MIA_TEST_NONE",
            CallError::MissingVariable("MIA_TEST_NONE".into()),
        ),
        ("MIA_TEST_ODD", CallError::InvalidKey),
    ] {
        assert_eq!(from(name).check_key(), Err(expected.clone()));
        let error = ask(&from(name)).unwrap_err();
        assert_eq!(error, expected);
        assert_eq!(error.field(), Some(Field::Key));
    }
    assert_eq!(mock.plain.requests().len(), 1);
}

/// A desktop session of its own, with a message bus and a keyring.
struct Desktop {
    folder: tempfile::TempDir,
    programs: Vec<Child>,
    bus: String,
}

impl Desktop {
    fn start() -> Self {
        let mut desktop = Self::locked();
        let mut keyring = Command::new("gnome-keyring-daemon")
            .args(["--foreground", "--unlock", "--components=secrets"])
            .env("DBUS_SESSION_BUS_ADDRESS", &desktop.bus)
            .env("XDG_RUNTIME_DIR", desktop.folder.path())
            .env("XDG_DATA_HOME", desktop.folder.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        keyring
            .stdin
            .take()
            .unwrap()
            .write_all(b"password")
            .unwrap();
        desktop.programs.push(keyring);
        let mut looks = 0..1000;
        while !desktop.has_keyring() {
            looks.next().expect("the keyring starts");
            thread::sleep(Duration::from_millis(20));
        }
        desktop
    }

    /// Whether the keyring is running. Using it any earlier would start another that is locked.
    fn has_keyring(&self) -> bool {
        let mut question = Command::new("dbus-send");
        question
            .args(["--session", "--print-reply", "--dest=org.freedesktop.DBus"])
            .args(["/", "org.freedesktop.DBus.GetNameOwner"])
            .arg("string:org.freedesktop.secrets")
            .env("DBUS_SESSION_BUS_ADDRESS", &self.bus);
        question.output().unwrap().status.success()
    }

    /// Here the message bus starts the keyring when it is first needed. It is locked, and there
    /// is nobody to ask for the password.
    fn locked() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut bus = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut bus)
            .unwrap();
        Self {
            folder,
            programs: vec![daemon],
            bus: bus.trim().into(),
        }
    }

    fn run(&self, test: &str) -> String {
        let mut program = this_program();
        program
            .env("DBUS_SESSION_BUS_ADDRESS", &self.bus)
            .env("MIA_TEST_FOLDER", self.folder.path());
        run_in(&mut program, test)
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        for program in &mut self.programs {
            let _ = program.kill();
            let _ = program.wait();
        }
    }
}

#[test]
fn the_keyring_keeps_one_key_for_one_address() {
    Desktop::start().run("use_the_keyring");
}

#[test]
#[ignore = "started by another test"]
fn use_the_keyring() {
    let mock = MockApi::start();
    let mut home = provider(&mock, Protocol::OpenAiChat);
    home.key = KeySource::Keyring;
    assert_eq!(home.check_key(), Err(CallError::MissingKey));
    assert_eq!(ask(&home).unwrap_err().field(), Some(Field::Key));

    home.store_key("sk-first").unwrap();
    home.store_key(&format!("{KEY}\n")).unwrap();
    ask(&home).unwrap();
    let sent =
        |mock: &MockApi| mock.plain.requests().pop().unwrap().http.headers["authorization"].clone();
    assert_eq!(sent(&mock), format!("Bearer {KEY}"));

    // Another address, even on the same server, gets nothing.
    let elsewhere = MockApi::start();
    let mut moved = home.clone();
    moved.base_url = provider(&elsewhere, Protocol::OpenAiChat).base_url;
    assert_eq!(ask(&moved), Err(CallError::MissingKey));
    moved.base_url = format!("{}/v2", mock.url());
    assert_eq!(ask(&moved), Err(CallError::MissingKey));
    assert!(elsewhere.wait_for(0).is_empty());

    // Neither does another provider at the same address.
    let mut other = home.clone();
    other.id = id(2);
    assert_eq!(ask(&other), Err(CallError::MissingKey));
    other.store_key("sk-other").unwrap();

    // The provider has only one key: that of its present address.
    moved.store_key("sk-moved").unwrap();
    assert_eq!(moved.check_key(), Ok(()));
    assert_eq!(home.check_key(), Err(CallError::MissingKey));

    moved.delete_key().unwrap();
    assert_eq!(moved.check_key(), Err(CallError::MissingKey));
    ask(&other).unwrap();
    assert_eq!(sent(&mock), "Bearer sk-other");
    assert_eq!(home.store_key(" "), Err(CallError::InvalidKey));
}

#[test]
fn without_a_keyring_that_opens_the_user_is_told() {
    let mut desktop = Desktop::locked();
    desktop.run("miss_the_keyring");
    desktop.bus = "unix:path=/nowhere".into();
    desktop.run("miss_the_keyring");
}

#[test]
#[ignore = "started by another test"]
fn miss_the_keyring() {
    let provider = Provider {
        key: KeySource::Keyring,
        ..provider(&MockApi::start(), Protocol::OpenAiChat)
    };
    for error in [
        provider.store_key(KEY).unwrap_err(),
        ask(&provider).unwrap_err(),
    ] {
        assert!(matches!(error, CallError::Keyring(_)), "{error:?}");
        assert_eq!(error.field(), Some(Field::Key));
        assert!(!reveals_the_key(&format!("{error:?} {error}")));
    }
}

/// Keeps all that is logged, at the finest level there is.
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

fn files_in(folder: &Path) -> Vec<Vec<u8>> {
    let entries = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap());
    entries
        .flat_map(|entry| match entry.file_type().unwrap() {
            kind if kind.is_dir() => files_in(&entry.path()),
            kind if kind.is_file() => vec![fs::read(entry.path()).unwrap()],
            _ => vec![],
        })
        .collect()
}

#[test]
fn the_key_is_in_no_file_no_log_no_error_and_no_debug_output() {
    let desktop = Desktop::start();
    let printed = desktop.run("use_a_key_in_every_way");
    assert!(!reveals_the_key(&printed), "{printed}");

    // The keyring's own file is encrypted, and mia's folder is beside it.
    let files = files_in(desktop.folder.path());
    assert!(files.len() > 1);
    for file in files {
        assert!(!reveals_the_key(&String::from_utf8_lossy(&file)));
    }
}

#[test]
#[ignore = "started by another test"]
fn use_a_key_in_every_way() {
    log::set_logger(&LOGGED).unwrap();
    log::set_max_level(LevelFilter::Trace);
    let folder = std::env::var("MIA_TEST_FOLDER").unwrap();

    let mock = MockApi::start();
    let echo = format!("Incorrect API key provided: {KEY}.");
    let mut said = String::new();
    let mut settings = Settings::default();
    for (n, protocol) in PROTOCOLS.into_iter().enumerate() {
        let mut provider = Provider {
            id: id(n as u128),
            key: KeySource::Keyring,
            headers: [("X-Gateway-Key".into(), "key={key}".into())].into(),
            ..provider(&mock, protocol)
        };
        provider.store_key(KEY).unwrap();
        for status in [400, 401, 404, 429, 500] {
            mock.plain.push(Failure::new(status, &echo));
            let error = ask(&provider).unwrap_err();
            assert!(error.to_string().contains("Incorrect API key"), "{error}");
            said += &format!("{error} {error:?} {:?}\n", error.field());
        }
        // Here the key is where a long message is cut off.
        let long = format!("{}{KEY}", "a".repeat(480));
        mock.plain.push(Failure::new(400, long));
        said += &format!("{}\n", ask(&provider).unwrap_err());
        provider.headers.clear();
        ask(&provider).unwrap();
        provider.list_models(&Cancel::new()).unwrap_err();

        provider.proxy = Proxy::Address("http://127.0.0.1:9".into());
        said += &format!("{:?}\n", ask(&provider).unwrap_err());
        said += &format!("{provider:?}\n");
        settings.providers.push(provider);
    }
    let sent = mock.plain.requests();
    assert!(
        sent.iter()
            .all(|request| reveals_the_key(&format!("{:?}", request.http.headers)))
    );

    let (mut store, _) = Store::open(&Path::new(&folder).join("mia")).unwrap();
    let json = serde_json::to_value(&settings).unwrap();
    store
        .save(&[Change::Setting(Settings::NAME, &json)])
        .unwrap();

    let logged = LOGGED.0.lock().unwrap();
    assert!(logged.contains("ureq"), "the calls were not logged at all");
    assert!(!reveals_the_key(&said), "{said}");
    assert!(!reveals_the_key(&logged), "the key was logged");
}
