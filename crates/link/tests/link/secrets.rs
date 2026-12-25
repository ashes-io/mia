//! Secrets go over the link one way, towards the service, and from another computer only when it
//! is paired and the line is encrypted.

use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
    time::Duration,
};

use mia_domain::*;
use mia_link::{Called, Carrier, Service, call_over};
use mia_models::{CallError, KeySource, Model, Protocol, Provider, Proxy};
use mock_api::{Answer, MockApi};
use serde_json::json;
use tungstenite::Message;

use crate::{
    agent::{PATIENCE, SCRIPTED},
    bench::new_id,
    house::{House, build, frame},
};

const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";
const NEXT_KEY: &str = "sk-RWRWRWRWRWRWRWRWRWRWRWRWRWRWRWRW";

fn reveals_any(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.contains("QZQZ") || text.contains("RWRW")
}

type Recorded = Arc<Mutex<Vec<u8>>>;

/// A connection that notes every byte written to it, and claims to be from another computer.
struct TappedCarrier {
    stream: UnixStream,
    paired_and_encrypted: bool,
    written: Recorded,
}

impl Carrier for TappedCarrier {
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
        false
    }

    fn is_paired_and_encrypted(&self) -> bool {
        self.paired_and_encrypted
    }
}

/// Opens a window over a tapped connection from another computer: `(window, to_service, to_window)`.
fn remote_window(house: &House, paired_and_encrypted: bool) -> (Service, Recorded, Recorded) {
    let (client_stream, server_stream) = UnixStream::pair().unwrap();
    let to_service = Recorded::default();
    let to_window = Recorded::default();
    let server_carrier = Arc::new(TappedCarrier {
        stream: server_stream,
        paired_and_encrypted,
        written: to_window.clone(),
    });
    let client_carrier = Arc::new(TappedCarrier {
        stream: client_stream,
        paired_and_encrypted,
        written: to_service.clone(),
    });
    house.windows.let_in(server_carrier).unwrap();
    let Called::Service(caller) = call_over(client_carrier, &build()).unwrap() else {
        panic!("the service did not answer");
    };
    let revive = || Err(io::Error::other("nobody does that"));
    let window = caller.open_window(revive, |_, _| {}).unwrap();
    house.opens();
    (window, to_service, to_window)
}

fn provider_for(mock: &MockApi) -> Provider {
    let mut provider = Provider::new(
        new_id(),
        "Home",
        Protocol::OpenAiChat,
        format!("{}/v1", mock.url()),
    );
    provider.key = KeySource::Keyring;
    provider.proxy = Proxy::None;
    provider.retries = 0;
    provider
}

#[test]
fn a_window_enters_replaces_and_removes_secrets_and_never_receives_one_back() {
    let house = House::new();
    let (window, _to_service, to_window) = remote_window(&house, true);
    let mock = MockApi::start();
    mock.offer([mock_api::Model::new("m-1")]);
    let home = provider_for(&mock);

    assert_eq!(
        window.check_key(home.clone()).wait().unwrap(),
        Err(CallError::MissingKey)
    );
    window
        .store_key(home.clone(), Secret::new(KEY))
        .wait()
        .unwrap()
        .unwrap();
    assert_eq!(window.check_key(home.clone()).wait().unwrap(), Ok(()));
    window
        .store_key(home.clone(), Secret::new(NEXT_KEY))
        .wait()
        .unwrap()
        .unwrap();
    let models = window
        .list_models(home.clone(), Cancel::new())
        .wait()
        .unwrap()
        .unwrap();
    assert_eq!(models, [Model::new("m-1")]);
    mock.plain.push(Answer::new().text("ok"));
    window
        .test_model(
            home.clone(),
            Model::new("m-1"),
            BTreeMap::new(),
            Cancel::new(),
        )
        .wait()
        .unwrap()
        .unwrap();
    let sent = &mock.plain.requests().pop().unwrap().http.headers["authorization"];
    assert_eq!(sent, &format!("Bearer {NEXT_KEY}"));

    window.delete_key(home.clone()).wait().unwrap().unwrap();
    assert_eq!(
        window.check_key(home.clone()).wait().unwrap(),
        Err(CallError::MissingKey)
    );

    // Agent secret variables, and locked / missing keyring errors over the link.
    let agent = AgentId(SCRIPTED.into());
    window
        .send(Command::Set {
            name: AgentSettings::NAME.into(),
            value: json!({"agents": {SCRIPTED: {"environment": {"TOKEN": "Secret"}}}}),
        })
        .wait()
        .unwrap();
    window
        .store_variable(agent.clone(), "TOKEN".into(), Secret::new(KEY))
        .wait()
        .unwrap();
    assert!(window.find(agent.clone()).wait().is_ok());

    house.bench.keyring.lock();
    let locked = window.check_key(home.clone()).wait().unwrap().unwrap_err();
    assert!(matches!(locked, CallError::Keyring(_)), "{locked:?}");
    let refused = window
        .store_variable(agent.clone(), "TOKEN".into(), Secret::new(NEXT_KEY))
        .wait()
        .unwrap_err();
    assert!(matches!(refused, Refused::Keyring(_)), "{refused:?}");

    house.bench.keyring.unlock();
    window
        .delete_variable(agent.clone(), "TOKEN".into())
        .wait()
        .unwrap();
    assert_eq!(
        window.find(agent).wait(),
        Err(Refused::Agent(Obstacle::NoSecret("TOKEN".into())))
    );

    // Not a single byte sent from the service towards the window ever holds any secret.
    assert!(!reveals_any(&to_window.lock().unwrap()));
}

#[test]
fn another_computer_without_pairing_and_encryption_cannot_send_a_secret() {
    let house = House::new();
    let (window, to_service, _to_window) = remote_window(&house, false);
    let mock = MockApi::start();
    let home = provider_for(&mock);
    let agent = AgentId(SCRIPTED.into());

    assert_eq!(
        window.store_key(home.clone(), Secret::new(KEY)).wait(),
        Err(Refused::NotEncrypted)
    );
    assert_eq!(
        window
            .store_variable(agent.clone(), "TOKEN".into(), Secret::new(KEY))
            .wait(),
        Err(Refused::NotEncrypted)
    );
    // The window did not even write the secret onto the unencrypted line.
    assert!(!reveals_any(&to_service.lock().unwrap()));

    // Even a peer that crafts a raw secret frame itself is refused by the service.
    let (client_stream, server_stream) = UnixStream::pair().unwrap();
    client_stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let rogue_carrier = Arc::new(TappedCarrier {
        stream: server_stream,
        paired_and_encrypted: false,
        written: Arc::default(),
    });
    house.windows.let_in(rogue_carrier).unwrap();
    let (mut socket, _) = tungstenite::client("ws://mia", client_stream).unwrap();
    let hello = json!({ "mia": build() }).to_string();
    socket.send(frame(0, hello.as_bytes())).unwrap();
    let _ = socket.read().unwrap();
    socket.send(frame(0, b"\"Window\"")).unwrap();
    let _ = house.opens();

    let place = json!({"Variable": {"agent": SCRIPTED, "name": "TOKEN"}})
        .to_string()
        .into_bytes();
    let mut raw = vec![2_u8];
    raw.extend_from_slice(&(place.len() as u32).to_le_bytes());
    raw.extend_from_slice(&place);
    raw.extend_from_slice(KEY.as_bytes());
    socket.send(frame(1, &raw)).unwrap();

    let Message::Binary(reply) = socket.read().unwrap() else {
        panic!("expected a binary answer");
    };
    let answer: Result<(), Refused> = serde_json::from_slice(&reply[8..]).unwrap();
    assert_eq!(answer, Err(Refused::NotEncrypted));

    // The keyring still has nothing.
    assert_eq!(
        house.window().check_key(home).wait().unwrap(),
        Err(CallError::MissingKey)
    );
}

#[test]
fn stopping_a_provider_call_on_a_window_cancels_it_at_once() {
    let house = House::new();
    let window = house.window();
    let mock = MockApi::start();
    let mut home = provider_for(&mock);
    home.key = KeySource::None;
    mock.plain.push(Answer::new().hold("never").text("ok"));

    let cancel = Cancel::new();
    let call = window.test_model(home, Model::new("m-1"), BTreeMap::new(), cancel.clone());
    mock.plain.wait_for(1);
    cancel.cancel();
    assert_eq!(call.wait(), Ok(Err(CallError::Cancelled)));
}
