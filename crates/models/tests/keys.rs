//! Where keys come from, and that they get nowhere else.

mod common;

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::Mutex,
};

use common::{PROMPT, PROTOCOLS, id, provider};
use log::{LevelFilter, Log, Metadata, Record};
use mia_domain::{KeyringError, ProviderId, Secret};
use mia_models::{
    CallError, Cancel, Field, KeySource, Keys, Model, Protocol, Provider, Proxy, Settings,
    sendable_key,
};
use mia_store::{Change, Store};
use mock_api::{Failure, MockApi};

/// Any few letters of it are enough to recognise it.
const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";

fn reveals_the_key(text: &str) -> bool {
    text.contains("QZQZ")
}

#[derive(Default)]
struct StandIn {
    variables: HashMap<String, String>,
    stored: Mutex<HashMap<(ProviderId, String), String>>,
    broken: Option<String>,
}

impl Keys for StandIn {
    fn variable(&self, name: &str) -> Option<String> {
        self.variables.get(name).cloned()
    }

    fn stored(&self, provider: &Provider, address: &str) -> Result<Option<Secret>, KeyringError> {
        if let Some(reason) = &self.broken {
            return Err(KeyringError(reason.clone()));
        }
        let found = self
            .stored
            .lock()
            .unwrap()
            .get(&(provider.id, address.to_owned()))
            .cloned();
        Ok(found.map(Secret::new))
    }
}

impl StandIn {
    fn store(&self, provider: &Provider, key: &str) -> Result<(), CallError> {
        let key = sendable_key(&Secret::new(key))?;
        let address = provider.key_address()?.to_owned();
        if let Some(reason) = &self.broken {
            return Err(CallError::Keyring(reason.clone()));
        }
        let mut stored = self.stored.lock().unwrap();
        stored.retain(|(id, _), _| *id != provider.id);
        stored.insert((provider.id, address), key.expose().to_owned());
        Ok(())
    }

    fn delete(&self, provider: &Provider) {
        self.stored
            .lock()
            .unwrap()
            .retain(|(id, _), _| *id != provider.id);
    }
}

fn ask_with_keys(
    provider: &Provider,
    keys: &dyn Keys,
) -> Result<mia_models::Completion, CallError> {
    provider.ask(
        &Model::new("m-1"),
        &BTreeMap::new(),
        &PROMPT,
        keys,
        &Cancel::new(),
    )
}

#[test]
fn a_key_is_read_from_the_variable_with_the_given_name() {
    let mut stand_in = StandIn::default();
    stand_in
        .variables
        .insert("MIA_TEST_KEY".into(), format!(" {KEY}\n"));
    stand_in
        .variables
        .insert("MIA_TEST_EMPTY".into(), String::new());
    stand_in
        .variables
        .insert("MIA_TEST_ODD".into(), "sk-ключ".into());
    let keys = &stand_in;

    let mock = MockApi::start();
    let from = |name: &str| Provider {
        key: KeySource::Environment(name.into()),
        ..provider(&mock, Protocol::AnthropicMessages)
    };
    ask_with_keys(&from("MIA_TEST_KEY"), keys).unwrap();
    assert_eq!(from("MIA_TEST_KEY").check_key(keys), Ok(()));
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
        assert_eq!(from(name).check_key(keys), Err(expected.clone()));
        let error = ask_with_keys(&from(name), keys).unwrap_err();
        assert_eq!(error, expected);
        assert_eq!(error.field(), Some(Field::Key));
    }
    assert_eq!(mock.plain.requests().len(), 1);
}

#[test]
fn the_keyring_keeps_one_key_for_one_address() {
    let stand_in = StandIn::default();
    let keys = &stand_in;
    let mock = MockApi::start();
    let mut home = provider(&mock, Protocol::OpenAiChat);
    home.key = KeySource::Keyring;
    assert_eq!(home.check_key(keys), Err(CallError::MissingKey));
    assert_eq!(
        ask_with_keys(&home, keys).unwrap_err().field(),
        Some(Field::Key)
    );

    stand_in.store(&home, "sk-first").unwrap();
    stand_in.store(&home, &format!("{KEY}\n")).unwrap();
    ask_with_keys(&home, keys).unwrap();
    let sent =
        |mock: &MockApi| mock.plain.requests().pop().unwrap().http.headers["authorization"].clone();
    assert_eq!(sent(&mock), format!("Bearer {KEY}"));

    // Another address, even on the same server, gets nothing.
    let elsewhere = MockApi::start();
    let mut moved = home.clone();
    moved.base_url = provider(&elsewhere, Protocol::OpenAiChat).base_url;
    assert_eq!(ask_with_keys(&moved, keys), Err(CallError::MissingKey));
    moved.base_url = format!("{}/v2", mock.url());
    assert_eq!(ask_with_keys(&moved, keys), Err(CallError::MissingKey));
    assert!(elsewhere.wait_for(0).is_empty());

    // Neither does another provider at the same address.
    let mut other = home.clone();
    other.id = id(2);
    assert_eq!(ask_with_keys(&other, keys), Err(CallError::MissingKey));
    stand_in.store(&other, "sk-other").unwrap();

    // The provider has only one key: that of its present address.
    stand_in.store(&moved, "sk-moved").unwrap();
    assert_eq!(moved.check_key(keys), Ok(()));
    assert_eq!(home.check_key(keys), Err(CallError::MissingKey));

    stand_in.delete(&moved);
    assert_eq!(moved.check_key(keys), Err(CallError::MissingKey));
    ask_with_keys(&other, keys).unwrap();
    assert_eq!(sent(&mock), "Bearer sk-other");
    assert_eq!(stand_in.store(&home, " "), Err(CallError::InvalidKey));
}

#[test]
fn without_a_keyring_that_opens_the_user_is_told() {
    let stand_in = StandIn {
        broken: Some("it is locked and was not unlocked".into()),
        ..StandIn::default()
    };
    let keys = &stand_in;
    let provider = Provider {
        key: KeySource::Keyring,
        ..provider(&MockApi::start(), Protocol::OpenAiChat)
    };
    for error in [
        stand_in.store(&provider, KEY).unwrap_err(),
        ask_with_keys(&provider, keys).unwrap_err(),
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
    let _ = log::set_logger(&LOGGED);
    log::set_max_level(LevelFilter::Trace);
    let folder = tempfile::tempdir().unwrap();
    let stand_in = StandIn::default();
    let keys = &stand_in;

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
        stand_in.store(&provider, KEY).unwrap();
        for status in [400, 401, 404, 429, 500] {
            mock.plain.push(Failure::new(status, &echo));
            let error = ask_with_keys(&provider, keys).unwrap_err();
            assert!(error.to_string().contains("Incorrect API key"), "{error}");
            said += &format!("{error} {error:?} {:?}\n", error.field());
        }
        // Here the key is where a long message is cut off.
        let long = format!("{}{KEY}", "a".repeat(480));
        mock.plain.push(Failure::new(400, long));
        said += &format!("{}\n", ask_with_keys(&provider, keys).unwrap_err());
        provider.headers.clear();
        ask_with_keys(&provider, keys).unwrap();
        provider.list_models(keys, &Cancel::new()).unwrap_err();

        provider.proxy = Proxy::Address("http://127.0.0.1:9".into());
        said += &format!("{:?}\n", ask_with_keys(&provider, keys).unwrap_err());
        said += &format!("{provider:?}\n");
        settings.providers.push(provider);
    }
    let sent = mock.plain.requests();
    assert!(
        sent.iter()
            .all(|request| reveals_the_key(&format!("{:?}", request.http.headers)))
    );

    let (mut store, _) = Store::open(&folder.path().join("mia")).unwrap();
    let json = serde_json::to_value(&settings).unwrap();
    store
        .save(&[Change::Setting(Settings::NAME, &json)])
        .unwrap();

    for file in files_in(folder.path()) {
        assert!(!reveals_the_key(&String::from_utf8_lossy(&file)));
    }
    let logged = LOGGED.0.lock().unwrap();
    assert!(logged.contains("ureq"), "the calls were not logged at all");
    assert!(!reveals_the_key(&said), "{said}");
    assert!(!reveals_the_key(&logged), "the key was logged");
}
