//! Using mia from another computer: TLS, pairing once, device keys, pre-authentication defences,
//! local proxy mode, and slow or broken lines.

use std::{
    io::{self, Write as _},
    net::{Shutdown, TcpListener, TcpStream},
    os::unix::fs::PermissionsExt as _,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

use mia_domain::*;
use mia_engine::MemoryKeyring;
use mia_link::{
    Build, Carrier, Certificate, ConnectError, Presence, RemoteDoor, Service, StoredTarget,
    open_remote_control, open_remote_window, pair_device,
    remote::{MAX_PRE_AUTH_BYTES, PreAuthCarrier, call_remote, tls_client, tls_server},
};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

use crate::{
    agent::PATIENCE,
    bench::{entries, text},
    house::{House, Sees, build, frame, rude, sees_the_same},
    pages::{BLUE, GREEN, SIZE, is, open, site},
};

fn setup_door(house: &House) -> (tempfile::TempDir, RemoteDoor, u16) {
    let folder = tempfile::tempdir().unwrap();
    let door = RemoteDoor::with_limits(
        folder.path(),
        build(),
        house.windows.doorway(),
        Duration::from_millis(500),
        Duration::from_secs(600),
    )
    .unwrap();
    door.change(RemoteChange::SetPort(0)).unwrap();
    door.change(RemoteChange::SetServiceName("studio.example".into()))
        .unwrap();
    let status = door.change(RemoteChange::SetEnabled(true)).unwrap();
    assert!(status.enabled);
    assert!(status.port > 0);
    (folder, door, status.port)
}

#[test]
fn tls_carrier_speaks_both_ways_at_once_and_keeps_its_key_private() {
    let folder = tempfile::tempdir().unwrap();
    let cert = Certificate::load_or_create(folder.path()).unwrap();
    let key_mode = std::fs::metadata(folder.path().join("certificate.key"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        key_mode, 0o600,
        "private key must be readable only by the user"
    );

    let again = Certificate::load_or_create(folder.path()).unwrap();
    assert_eq!(cert.fingerprint, again.fingerprint);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_cert = Certificate::load_or_create(folder.path()).unwrap();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        tls_server(stream, &server_cert, Duration::from_secs(5)).unwrap()
    });
    let client_stream = TcpStream::connect(addr).unwrap();
    let client = tls_client(client_stream, cert.fingerprint, Duration::from_secs(5)).unwrap();
    let server = server.join().unwrap();

    assert!(!client.is_here());
    assert!(!server.is_here());

    // Simultaneous full-duplex read and write across four threads must not deadlock.
    let payload = vec![0x5a_u8; 256 * 1024];
    let c_write = {
        let (client, payload) = (client.clone(), payload.clone());
        thread::spawn(move || {
            for _ in 0..8 {
                let mut left = &payload[..];
                while !left.is_empty() {
                    let n = client.write(left).unwrap();
                    left = &left[n..];
                }
            }
        })
    };
    let s_write = {
        let (server, payload) = (server.clone(), payload.clone());
        thread::spawn(move || {
            for _ in 0..8 {
                let mut left = &payload[..];
                while !left.is_empty() {
                    let n = server.write(left).unwrap();
                    left = &left[n..];
                }
            }
        })
    };
    let total = payload.len() * 8;
    let read_all = |carrier: Arc<dyn mia_link::Carrier>| {
        thread::spawn(move || {
            let mut got = 0;
            let mut buf = vec![0_u8; 16 * 1024];
            while got < total {
                let n = carrier.read(&mut buf).unwrap();
                assert!(n > 0);
                assert!(buf[..n].iter().all(|b| *b == 0x5a));
                got += n;
            }
        })
    };
    let c_read = read_all(client);
    let s_read = read_all(server);
    c_write.join().unwrap();
    s_write.join().unwrap();
    c_read.join().unwrap();
    s_read.join().unwrap();
}

#[test]
fn pairing_once_lets_a_device_reconnect_and_send_secrets_until_turned_away() {
    let house = House::new();
    let (_folder, door, port) = setup_door(&house);
    let status = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{port}")),
        })
        .unwrap();
    let code = status.pairing.as_ref().unwrap().code.clone();

    let keyring = Arc::new(MemoryKeyring::new());
    let (target, caller) = pair_device(&code, "Laptop", &*keyring, &build()).unwrap();
    assert_eq!(target.service_name, "studio.example");
    drop(caller);

    // The window opens with the stored device key alone, and can send secrets over TLS.
    let window = open_remote_window(target.clone(), keyring.clone(), build(), |_, _| {}).unwrap();
    house.opens();
    sees_the_same(&window, &house.bench);
    assert_eq!(door.status().devices.len(), 1);
    assert_eq!(door.status().devices[0].name, "Laptop");
    assert!(door.status().devices[0].connected);

    window
        .store_variable(
            AgentId("scripted".into()),
            "REMOTE_TOKEN".into(),
            Secret::new("tok-ok"),
        )
        .wait()
        .unwrap();

    // Turning the device away cuts off its open window at once and refuses further calls.
    let presence = Sees::new(window.presence());
    presence.until(|p| *p == Presence::Here);
    door.change(RemoteChange::TurnAway(target.device_id))
        .unwrap();
    house.closes();
    presence.until(|p| *p == Presence::ConnectFailed(ConnectError::TurnedAway));
    assert_eq!(
        call_remote(&target, &*keyring, &build()).err(),
        Some(ConnectError::TurnedAway)
    );
}

#[test]
fn graceful_remote_shutdown_transitions_to_reconnecting_not_ended() {
    let house = House::new();
    let (_folder, door, port) = setup_door(&house);
    let offer = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{port}")),
        })
        .unwrap()
        .pairing
        .unwrap();

    let keyring = Arc::new(MemoryKeyring::default());
    let (target, caller) = pair_device(&offer.code, "Laptop", &*keyring, &build()).unwrap();
    drop(caller);

    let window = open_remote_window(target, keyring, build(), |_, _| {}).unwrap();
    house.opens();
    let presence = Sees::new(window.presence());
    presence.until(|p| *p == Presence::Here);

    // A remote service shutting down cleanly sends goodbye; the remote link treats that as Gone
    // rather than Ended so the multi-environment client window stays open to reconnect or switch.
    house.windows.goodbye();
    presence.until(|p| *p == Presence::Gone);
    assert_ne!(window.current_presence(), Presence::Ended);
    window.close();
}

#[test]
fn wrong_reused_or_expired_codes_and_foreign_certificates_are_refused() {
    let house = House::new();
    let (_folder, door, port) = setup_door(&house);
    let offer = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{port}")),
        })
        .unwrap()
        .pairing
        .unwrap();

    let keyring = MemoryKeyring::new();
    assert_eq!(
        pair_device("not-a-code", "Laptop", &keyring, &build()).err(),
        Some(ConnectError::InvalidCode)
    );

    // A foreign certificate fingerprint in a crafted code is rejected during TLS handshake.
    let foreign_folder = tempfile::tempdir().unwrap();
    let foreign_cert = Certificate::load_or_create(foreign_folder.path()).unwrap();
    let tampered = tamper_code(&offer.code, Some(&foreign_cert.fingerprint_hex()), None);
    assert_eq!(
        pair_device(&tampered, "Laptop", &keyring, &build()).err(),
        Some(ConnectError::UntrustedCertificate)
    );

    // Wrong secret is rejected without consuming the valid code.
    let wrong_secret = tamper_code(&offer.code, None, Some("00000000000000000000000000000000"));
    assert_eq!(
        pair_device(&wrong_secret, "Laptop", &keyring, &build()).err(),
        Some(ConnectError::CodeRejected)
    );

    // First legitimate pairing succeeds; second use of the same code is rejected.
    let (_target, caller) = pair_device(&offer.code, "Laptop", &keyring, &build()).unwrap();
    drop(caller);
    assert_eq!(
        pair_device(&offer.code, "Second", &keyring, &build()).err(),
        Some(ConnectError::CodeRejected)
    );

    // An expired code is rejected.
    let short_folder = tempfile::tempdir().unwrap();
    let short_door = RemoteDoor::with_limits(
        short_folder.path(),
        build(),
        house.windows.doorway(),
        Duration::from_millis(500),
        Duration::from_millis(30),
    )
    .unwrap();
    short_door.change(RemoteChange::SetPort(0)).unwrap();
    let s = short_door.change(RemoteChange::SetEnabled(true)).unwrap();
    let expired = short_door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{}", s.port)),
        })
        .unwrap()
        .pairing
        .unwrap();
    thread::sleep(Duration::from_millis(60));
    assert_eq!(
        pair_device(&expired.code, "Late", &keyring, &build()).err(),
        Some(ConnectError::CodeRejected)
    );
}

#[test]
fn web_pages_oversized_messages_trickled_bytes_and_floods_are_turned_away_before_anyone_is_known() {
    let house = House::new();
    let (folder, door, port) = setup_door(&house);
    let cert = Certificate::load_or_create(folder.path()).unwrap();

    // 1. A web page connection carrying an `Origin` header is rejected at HTTP upgrade.
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let carrier = tls_client(stream, cert.fingerprint, Duration::from_secs(2)).unwrap();
    let request = tungstenite::http::Request::builder()
        .uri("ws://mia")
        .header("Host", "mia")
        .header("Origin", "https://evil.example")
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
        .body(())
        .unwrap();
    let bridged = CarrierIo(carrier);
    let origin_attempt = tungstenite::client(request, bridged);
    assert!(origin_attempt.is_err(), "Origin header must be rejected");

    // 2. An oversized message (> 4 KiB) before authentication is rejected.
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let carrier = tls_client(stream, cert.fingerprint, Duration::from_secs(2)).unwrap();
    let (mut ws, _) = tungstenite::client("ws://mia", CarrierIo(carrier)).unwrap();
    // Server sends only a 32-byte random challenge before auth — zero version or device info.
    let challenge = ws.read().unwrap();
    let challenge_text = String::from_utf8_lossy(&challenge.into_data()).into_owned();
    assert!(
        !challenge_text.contains(env!("CARGO_PKG_VERSION"))
            && !challenge_text.contains("studio.example")
    );
    let _ = ws.send(Message::Binary(vec![b'x'; 8192].into()));
    assert!(
        ws.read().is_err(),
        "oversized pre-auth frame must close connection"
    );

    // 3. A caller that trickles bytes past the 500ms pre-auth deadline is cut off.
    let mut trickler = TcpStream::connect(("127.0.0.1", port)).unwrap();
    trickler
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    trickler.write_all(&[0x16, 0x03]).unwrap();
    thread::sleep(Duration::from_millis(650));
    let mut buf = [0_u8; 16];
    let n = trickler.read(&mut buf).unwrap_or(0);
    assert_eq!(
        n, 0,
        "byte-trickling caller must be disconnected at deadline"
    );

    // 4. Repeated bad pairing attempts trigger TooManyAttempts throttling.
    let offer = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{port}")),
        })
        .unwrap()
        .pairing
        .unwrap();
    let bad = tamper_code(&offer.code, None, Some("11111111111111111111111111111111"));
    let keyring = MemoryKeyring::new();
    let mut throttled = false;
    for _ in 0..10 {
        if pair_device(&bad, "Attacker", &keyring, &build()).err()
            == Some(ConnectError::TooManyAttempts)
        {
            throttled = true;
            break;
        }
    }
    assert!(throttled, "repeated bad attempts must be throttled");
}

#[test]
fn a_local_proxy_reaches_loopback_only() {
    let house = House::new();
    let folder = tempfile::tempdir().unwrap();
    let door = RemoteDoor::open(folder.path(), build(), house.windows.doorway()).unwrap();
    door.change(RemoteChange::SetTls(RemoteTls::Proxy)).unwrap();
    door.change(RemoteChange::SetPort(0)).unwrap();
    let status = door.change(RemoteChange::SetEnabled(true)).unwrap();
    assert!(
        status
            .addresses
            .iter()
            .all(|a| a.starts_with("127.0.0.1:") || a.starts_with("[::1]:")),
        "proxy mode must listen on loopback only: {:?}",
        status.addresses
    );

    // Put a simple TCP proxy in front of the service's loopback port.
    let (proxy_port, _stop) = start_tcp_proxy(status.port);
    let offer = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("ws://127.0.0.1:{proxy_port}")),
        })
        .unwrap()
        .pairing
        .unwrap();

    // Non-loopback ws:// is refused by the client even if crafted into a pairing code.
    let non_loopback = tamper_address(&offer.code, "ws://198.51.100.12:7443");
    let keyring = MemoryKeyring::new();
    assert_eq!(
        pair_device(&non_loopback, "Laptop", &keyring, &build()).err(),
        Some(ConnectError::UnencryptedAddress)
    );

    let (target, caller) = pair_device(&offer.code, "Laptop", &keyring, &build()).unwrap();
    assert!(target.fingerprint.is_none());
    drop(caller);
}

#[test]
fn versions_may_differ_where_both_ends_name_the_same_protocol() {
    let house = House::new();
    let other = || Build::from(String::from("0.9.9 1 1.000000000"));
    let folder = tempfile::tempdir().unwrap();
    let door = RemoteDoor::open(folder.path(), other(), house.windows.doorway()).unwrap();
    door.change(RemoteChange::SetTls(RemoteTls::Proxy)).unwrap();
    door.change(RemoteChange::SetPort(0)).unwrap();
    let port = door.change(RemoteChange::SetEnabled(true)).unwrap().port;
    let keyring = Arc::new(MemoryKeyring::new());
    let pair = |port: u16, build: Build| {
        let address = Some(format!("ws://127.0.0.1:{port}"));
        let offer = door.change(RemoteChange::PairDevice { address }).unwrap();
        pair_device(&offer.pairing.unwrap().code, "Phone", &*keyring, &build)
    };
    let mismatch = |window: &str| {
        Some(ConnectError::VersionMismatch {
            service_version: "0.9.9".into(),
            window_version: window.into(),
        })
    };

    let (target, caller) = pair(port, build()).unwrap();
    drop(caller);
    let window = open_remote_window(target, keyring.clone(), build(), |_, _| {}).unwrap();
    house.opens();
    sees_the_same(&window, &house.bench);
    drop(window);
    house.closes();

    // An end that names none is so old that only its own version understands it.
    let forgets = start_meddler(port, |said| drop(said.remove("protocol")));
    let here = env!("CARGO_PKG_VERSION");
    assert_eq!(pair(forgets, build()).err(), mismatch(here));
    assert!(pair(forgets, other()).is_ok());

    let differs = start_meddler(port, |said| drop(said.insert("protocol".into(), json!(0))));
    assert_eq!(pair(differs, build()).err(), mismatch(here));
    assert_eq!(pair(differs, other()).err(), mismatch("0.9.9"));

    // The service does not count on the window to go by itself.
    let only_the_knock = start_meddler(port, |said| {
        if said.contains_key("signature") {
            said.remove("protocol");
        }
    });
    let (_, caller) = pair(only_the_knock, build()).unwrap();
    assert!(caller.ask(json!("hello")).is_err());
    assert!(house.heard.try_recv().is_err());
}

#[test]
fn a_slow_or_broken_line_compresses_and_drops_old_page_frames_and_sends_words_once() {
    let house = House::new();
    let (session, actor) = house.bench.session();
    let (_folder, door, service_port) = setup_door(&house);

    // Put a controllable proxy in front so we can count bytes and break/restore the line.
    let proxy = BreakableProxy::start(service_port, Duration::from_millis(25));
    let offer = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{}", proxy.port)),
        })
        .unwrap()
        .pairing
        .unwrap();
    let keyring = Arc::new(MemoryKeyring::new());
    let (target, caller) = pair_device(&offer.code, "Laptop", &*keyring, &build()).unwrap();
    drop(caller);

    let window = open_remote_window(target, keyring, build(), |_, _| {}).unwrap();
    house.opens();
    let presence = Sees::new(window.presence());
    presence.until(|p| *p == Presence::Here);
    let waiting = Sees::new(window.waiting());
    waiting.until(|n| *n == 0);

    // 1. Page frames over a remote link are compressed far below raw RGBA size (800*600*4 = 1.92 MB).
    let before_bytes = proxy.bytes_to_client();
    let page = open(&window, session, &site());
    let (view, screens) = window.view(page, SIZE);
    let screens = Sees::new(screens);
    screens.until(|screen| is(screen, SIZE, BLUE));
    let frame_bytes = proxy.bytes_to_client() - before_bytes;
    let raw_rgba = (SIZE.width * SIZE.height * 4) as usize;
    assert!(
        frame_bytes < raw_rgba / 5,
        "remote page frame should be compressed (< {} bytes), got {frame_bytes}",
        raw_rgba / 5
    );
    view.input(mia_browser::Input::Pointer(
        mia_browser::Point { x: 200.0, y: 150.0 },
        mia_browser::Pointer::Press(mia_browser::Button::Left),
        mia_browser::Modifiers::default(),
    ));
    screens.until(|screen| is(screen, SIZE, GREEN));
    drop(view);

    // 2. Break the line in the middle of a turn, queue user words while disconnected, and restore:
    //    nothing is lost and nothing is sent twice.
    window
        .send(SessionCommand::Say {
            session,
            words: "First turn".into(),
            steer: false,
        })
        .wait()
        .unwrap();
    actor.begins();

    proxy.cut();
    presence.until(|p| *p == Presence::Gone);

    let queued = window.send(SessionCommand::Say {
        session,
        words: "Written while offline".into(),
        steer: false,
    });
    waiting.until(|n| *n == 1);

    actor.says("First answer");
    actor.ends(Outcome::Completed);

    proxy.restore();
    presence.until(|p| *p == Presence::Here);
    queued.wait().unwrap();
    waiting.until(|n| *n == 0);

    actor.begins();
    actor.says("Second answer");
    actor.ends(Outcome::Completed);

    let talk = Sees::new(window.session(session));
    talk.until(|news| entries(news).contains(&text("Second answer")));
    let all = house.bench.transcript(session);
    let count = all
        .iter()
        .filter(|e| matches!(e, Entry::User(w) if w.text == "Written while offline"))
        .count();
    assert_eq!(count, 1, "queued message must arrive exactly once");
}

/// Pairs a device that reaches the service over a line that can be cut.
fn pairs_over(door: &RemoteDoor, proxy: &BreakableProxy) -> (StoredTarget, Arc<MemoryKeyring>) {
    let address = Some(format!("127.0.0.1:{}", proxy.port));
    let offer = door.change(RemoteChange::PairDevice { address }).unwrap();
    let keyring = Arc::new(MemoryKeyring::new());
    let code = offer.pairing.unwrap().code;
    let (target, _) = pair_device(&code, "Phone", &*keyring, &build()).unwrap();
    (target, keyring)
}

/// A window that reaches the service over a line that can be cut.
fn window_over(house: &House, door: &RemoteDoor, proxy: &BreakableProxy) -> Service {
    let (target, keyring) = pairs_over(door, proxy);
    let window = open_remote_window(target, keyring, build(), |_, _| {}).unwrap();
    house.opens();
    sees_the_same(&window, &house.bench);
    window
}

#[test]
fn a_phone_follows_and_commands_without_ever_counting_as_a_window() {
    let house = House::new();
    let (_folder, door, port) = setup_door(&house);
    let proxy = BreakableProxy::start(port, Duration::ZERO);
    let (target, keyring) = pairs_over(&door, &proxy);
    let phone = open_remote_control(target, keyring, build()).unwrap();
    let presence = Sees::new(phone.presence());

    let works = || {
        presence.until(|it| *it == Presence::Here);
        let project = tempfile::tempdir().unwrap();
        let add = ProjectCommand::Add(project.path().to_owned());
        phone.send(add).wait().unwrap();
        let seen = sees_the_same(&phone, &house.bench);
        assert!(seen.projects.iter().any(|it| it.path == project.path()));
        assert_eq!(house.windows.open(), []);
        assert_eq!(house.windows.open_remote(), []);
    };
    works();
    proxy.cut();
    presence.until(|it| *it == Presence::Gone);
    proxy.restore();
    works();
    drop(phone);
    assert!(house.heard.try_recv().is_err(), "no window came or went");

    let mut another = rude(house.run.path(), &build(), r#""Control""#);
    another.send(frame(1, br#""Workbench""#)).unwrap();
    let _hello = another.read().unwrap();
    let _workbench = another.read().unwrap();
    house.windows.goodbye();
    assert_eq!(another.read().unwrap(), frame(0, br#""Goodbye""#));
}

#[test]
fn a_service_that_stays_away_is_dialed_less_and_less_often_until_somebody_asks() {
    let house = House::new();
    let (_folder, door, port) = setup_door(&house);
    let proxy = BreakableProxy::start(port, Duration::ZERO);
    let window = window_over(&house, &door, &proxy);
    let presence = Sees::new(window.presence());

    let grows = || {
        let dials = proxy.dialed(5);
        let pauses = dials.windows(2).map(|two| two[1] - two[0]);
        for (pause, least) in pauses.zip([100, 200, 400, 800]) {
            let least = Duration::from_millis(least * 3 / 4);
            assert!(pause >= least, "{pause:?} is less than {least:?}");
        }
    };
    proxy.cut();
    grows();
    let asked = Instant::now();
    window.try_again();
    let dials = proxy.dialed(6);
    assert!(dials[5] - asked < Duration::from_millis(1000));

    proxy.restore();
    presence.until(|it| *it == Presence::Gone);
    presence.until(|it| *it == Presence::Here);
    sees_the_same(&window, &house.bench);
    let cut = Instant::now();
    proxy.cut();
    assert!(
        proxy.dialed(3)[2] - cut < Duration::from_millis(1200),
        "it begins anew"
    );
    grows();

    let closed = Instant::now();
    drop(window);
    assert!(presence.is_over());
    assert!(
        closed.elapsed() < Duration::from_millis(1000),
        "nobody waits for that"
    );
}

#[test]
fn a_service_that_lets_windows_in_and_hangs_up_is_not_dialed_all_the_time() {
    let house = House::new();
    let (_folder, door, port) = setup_door(&house);
    let proxy = BreakableProxy::start(port, Duration::ZERO);
    let _window = window_over(&house, &door, &proxy);
    proxy.dials.lock().unwrap().clear();
    house.windows.goodbye();
    let dials = proxy.dialed(4);
    assert!(dials[3] - dials[0] >= Duration::from_millis(500));
}

#[test]
fn another_network_is_dialed_over_at_once_even_while_somebody_speaks_into_the_old_one() {
    let house = House::new();
    let (_folder, door, port) = setup_door(&house);
    let proxy = BreakableProxy::start(port, Duration::ZERO);
    let window = window_over(&house, &door, &proxy);
    let presence = Sees::new(window.presence());
    presence.until(|it| *it == Presence::Here);

    proxy.goes_dead();
    thread::scope(|scope| {
        // More than fits on the way.
        let speaks = scope.spawn(|| window.keep_file(None, "a".repeat(64 << 20), Vec::new()));
        thread::sleep(Duration::from_millis(500));
        assert!(!speaks.is_finished());
        window.try_again();
        presence.until(|it| *it == Presence::Gone);
        presence.until(|it| *it == Presence::Here);
        assert!(speaks.join().unwrap().wait().is_err());
    });
    sees_the_same(&window, &house.bench);
}

#[test]
fn remote_window_lists_service_folders_uploads_files_and_fetches_browser_downloads() {
    let house = House::new();
    let (session, _actor) = house.bench.session();
    let (_folder, door, port) = setup_door(&house);
    let offer = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{port}")),
        })
        .unwrap()
        .pairing
        .unwrap();
    let keyring = Arc::new(MemoryKeyring::new());
    let (target, caller) = pair_device(&offer.code, "Laptop", &*keyring, &build()).unwrap();
    drop(caller);
    let window = open_remote_window(target, keyring, build(), |_, _| {}).unwrap();
    house.opens();

    // 1. Browsing folders on the service machine, and adding a project.
    let service_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(service_dir.path().join("alpha-project")).unwrap();
    let listed = window
        .list_folder(Some(service_dir.path().to_path_buf()))
        .wait()
        .unwrap();
    assert_eq!(
        listed.path,
        std::fs::canonicalize(service_dir.path()).unwrap()
    );
    assert!(
        listed
            .entries
            .iter()
            .any(|e| e.name == "alpha-project" && e.is_dir)
    );
    window
        .send(ProjectCommand::Add(
            service_dir.path().join("alpha-project"),
        ))
        .wait()
        .unwrap();
    let wb = Sees::new(window.workbench());
    let _ = wb.until(|state| {
        state
            .as_ref()
            .is_ok_and(|w| w.projects.iter().any(|p| p.name == "alpha-project"))
    });

    // 2. Uploading a non-image conversation file from the remote computer stores it on the service.
    let service_file = window
        .keep_file(Some(session), "spec.md".into(), b"# Spec\nHello".to_vec())
        .wait()
        .unwrap();
    assert!(service_file.ends_with("spec.md"));
    assert_eq!(
        std::fs::read_to_string(&service_file).unwrap(),
        "# Spec\nHello"
    );

    // 3. Uploading a file to a browser page from another computer and saving a browser download.
    let file_site = upload_and_download_site();
    let browsing = Sees::new(window.browsing());
    let page = open(&window, session, &file_site);
    browsing.until(|b| {
        b.pages
            .get(&session)
            .is_some_and(|ps| ps.iter().any(|p| p.id == page && p.title == "Ready"))
    });
    let (view, screens) = window.view(page, SIZE);
    let screens = Sees::new(screens);
    screens.until(|s| s.picture.is_some());

    // Click the full-page `<input type="file">` to open the file request, then upload a client file
    // and delete the client file immediately to prove Chrome reads the uploaded copy on the service.
    view.input(mia_browser::Input::Pointer(
        mia_browser::Point { x: 200.0, y: 150.0 },
        mia_browser::Pointer::Press(mia_browser::Button::Left),
        mia_browser::Modifiers::default(),
    ));
    view.input(mia_browser::Input::Pointer(
        mia_browser::Point { x: 200.0, y: 150.0 },
        mia_browser::Pointer::Release(mia_browser::Button::Left),
        mia_browser::Modifiers::default(),
    ));
    browsing.until(|b| {
        b.pages
            .get(&session)
            .is_some_and(|ps| ps.iter().any(|p| p.id == page && p.wants_files.is_some()))
    });

    let client_dir = tempfile::tempdir().unwrap();
    let client_file = client_dir.path().join("client-note.txt");
    std::fs::write(&client_file, "uploaded-from-afar").unwrap();
    view.give_files(vec![client_file.clone()]);
    std::fs::remove_file(&client_file).unwrap();

    // The page reads the uploaded file, sets its title, and triggers a download.
    browsing.until(|b| {
        b.pages.get(&session).is_some_and(|ps| {
            ps.iter()
                .any(|p| p.id == page && p.title == "client-note.txt:uploaded-from-afar")
        })
    });
    let mut downloaded_path = None;
    browsing.until(|b| {
        for event in &b.events {
            if let mia_browser::Event::Downloaded(s, path) = event
                && *s == session
            {
                downloaded_path = Some(path.clone());
                return true;
            }
        }
        false
    });
    let downloaded_path = downloaded_path.unwrap();
    let bytes = window
        .read_download(session, &downloaded_path)
        .wait()
        .unwrap();
    assert_eq!(bytes, b"from-browser-download");

    // Arbitrary paths on the service cannot be read through `read_download`.
    assert!(window.read_download(session, &service_file).wait().is_err());
}

fn upload_and_download_site() -> String {
    use std::io::BufRead as _;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut reader = io::BufReader::new(&stream);
            let mut req = String::new();
            let _ = reader.read_line(&mut req);
            while reader.read_line(&mut String::new()).unwrap_or(0) > 2 {}
            if req.contains("/report.txt") {
                let body = "from-browser-download";
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"report.txt\"\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
            } else {
                let html = "<!doctype html><title>Ready</title><body style='margin:0'>\
                    <input id='f' type='file' style='display:block;width:100vw;height:100vh'>\
                    <a id='d' href='/report.txt' download='report.txt'>dl</a>\
                    <script>\
                    f.onchange = async () => {\
                      const file = f.files[0];\
                      const body = await file.text();\
                      document.title = file.name + ':' + body;\
                      location.href = '/report.txt';\
                    };\
                    </script></body>";
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{html}",
                    html.len()
                );
            }
        }
    });
    address
}

struct CarrierIo(Arc<dyn mia_link::Carrier>);

impl io::Read for CarrierIo {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.0.read(into)
    }
}

impl io::Write for CarrierIo {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn tamper_code(code: &str, new_fp: Option<&str>, new_secret: Option<&str>) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let encoded = code.strip_prefix("mia1-").expect("mia1- prefix");
    let mut json: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap();
    if let Some(fp) = new_fp {
        json["f"] = serde_json::Value::String(fp.into());
    }
    if let Some(secret) = new_secret {
        json["s"] = serde_json::Value::String(secret.into());
    }
    format!(
        "mia1-{}",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json).unwrap())
    )
}

fn tamper_address(code: &str, new_address: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let encoded = code.strip_prefix("mia1-").expect("mia1- prefix");
    let mut json: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap();
    json["a"] = serde_json::Value::String(new_address.into());
    format!(
        "mia1-{}",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json).unwrap())
    )
}

fn start_tcp_proxy(target_port: u16) -> (u16, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    thread::spawn(move || {
        for client in listener.incoming().flatten() {
            if flag.load(Relaxed) {
                break;
            }
            if let Ok(server) = TcpStream::connect(("127.0.0.1", target_port)) {
                join(client, server);
            }
        }
    });
    (port, stop)
}

fn join(client: TcpStream, server: TcpStream) {
    let (c2, s2) = (client.try_clone().unwrap(), server.try_clone().unwrap());
    thread::spawn(move || {
        let _ = io::copy(&mut &client, &mut &s2);
        let _ = s2.shutdown(Shutdown::Both);
    });
    thread::spawn(move || {
        let _ = io::copy(&mut &server, &mut &c2);
        let _ = c2.shutdown(Shutdown::Both);
    });
}

/// A proxy that changes what the two ends say until they have met.
fn start_meddler(
    target_port: u16,
    change: impl Fn(&mut serde_json::Map<String, Value>) + Send + 'static,
) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let pass = |from: &mut WebSocket<TcpStream>, to: &mut WebSocket<TcpStream>| {
            let said = from.read().unwrap().into_data();
            let (number, said) = said.split_first_chunk().unwrap();
            let mut said: Value = serde_json::from_slice(said).unwrap();
            let parts = said.as_object_mut().unwrap().values_mut();
            parts.filter_map(Value::as_object_mut).for_each(&change);
            let said = serde_json::to_vec(&said).unwrap();
            to.send(frame(u64::from_le_bytes(*number), &said)).unwrap();
        };
        for window in listener.incoming().flatten() {
            let service = TcpStream::connect(("127.0.0.1", target_port)).unwrap();
            let mut window = tungstenite::accept(window).unwrap();
            let (mut service, _) = tungstenite::client("ws://mia", service).unwrap();
            pass(&mut service, &mut window);
            pass(&mut window, &mut service);
            pass(&mut service, &mut window);
            join(window.into_inner(), service.into_inner());
        }
    });
    port
}

struct BreakableProxy {
    port: u16,
    down: Arc<AtomicBool>,
    /// When it was called.
    dials: Arc<std::sync::Mutex<Vec<Instant>>>,
    /// How many of the first calls nothing gets through any more, without anybody noticing.
    dead: Arc<AtomicUsize>,
    active: Arc<std::sync::Mutex<Vec<TcpStream>>>,
    to_client: Arc<AtomicUsize>,
}

impl BreakableProxy {
    fn start(target_port: u16, delay: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let down = Arc::new(AtomicBool::new(false));
        let active = Arc::new(std::sync::Mutex::new(Vec::<TcpStream>::new()));
        let to_client = Arc::new(AtomicUsize::new(0));
        let (down_flag, active_list, counter) = (down.clone(), active.clone(), to_client.clone());
        let (dials, dead) = (Arc::<std::sync::Mutex<Vec<_>>>::default(), Arc::default());
        let (dialed, is_dead) = (dials.clone(), Arc::<AtomicUsize>::clone(&dead));
        thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let number = {
                    let mut dialed = dialed.lock().unwrap();
                    dialed.push(Instant::now());
                    dialed.len()
                };
                if down_flag.load(Relaxed) {
                    let _ = client.shutdown(Shutdown::Both);
                    continue;
                }
                let Ok(server) = TcpStream::connect(("127.0.0.1", target_port)) else {
                    continue;
                };
                {
                    let mut list = active_list.lock().unwrap();
                    if let (Ok(c_hold), Ok(s_hold)) = (client.try_clone(), server.try_clone()) {
                        list.push(c_hold);
                        list.push(s_hold);
                    }
                }
                let (c2, s2) = (client.try_clone().unwrap(), server.try_clone().unwrap());
                let down1 = down_flag.clone();
                let (dead1, dead2) = (is_dead.clone(), is_dead.clone());
                let waits = move |dead: &AtomicUsize| {
                    while number <= dead.load(Relaxed) {
                        thread::sleep(Duration::from_millis(5));
                    }
                };
                thread::spawn(move || {
                    let mut buf = [0_u8; 8192];
                    let reader = client;
                    let mut writer = s2;
                    while let Ok(n @ 1..) = reader.read(&mut buf) {
                        waits(&dead1);
                        if down1.load(Relaxed) {
                            break;
                        }
                        thread::sleep(delay);
                        if writer.write_all(&buf[..n]).is_err() {
                            break;
                        }
                    }
                    let _ = writer.shutdown(Shutdown::Both);
                });
                let (down2, counted) = (down_flag.clone(), counter.clone());
                thread::spawn(move || {
                    let mut buf = [0_u8; 8192];
                    let reader = server;
                    let mut writer = c2;
                    while let Ok(n @ 1..) = reader.read(&mut buf) {
                        waits(&dead2);
                        if down2.load(Relaxed) {
                            break;
                        }
                        counted.fetch_add(n, Relaxed);
                        thread::sleep(delay);
                        if writer.write_all(&buf[..n]).is_err() {
                            break;
                        }
                    }
                    let _ = writer.shutdown(Shutdown::Both);
                });
            }
        });
        Self {
            port,
            down,
            dials,
            dead,
            active,
            to_client,
        }
    }

    /// Waits until it has been called so often since it was cut, and says when that was.
    fn dialed(&self, times: usize) -> Vec<Instant> {
        let begun = Instant::now();
        loop {
            let dials = self.dials.lock().unwrap().clone();
            if dials.len() >= times {
                return dials;
            }
            assert!(begun.elapsed() < PATIENCE, "dialed {} times", dials.len());
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Nothing gets through the connections there are any more, and nobody is told.
    fn goes_dead(&self) {
        self.dead.store(self.dials.lock().unwrap().len(), Relaxed);
    }

    fn bytes_to_client(&self) -> usize {
        self.to_client.load(Relaxed)
    }

    fn cut(&self) {
        self.down.store(true, Relaxed);
        self.dials.lock().unwrap().clear();
        for stream in self.active.lock().unwrap().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn restore(&self) {
        self.down.store(false, Relaxed);
    }
}

#[test]
fn pre_auth_rejects_large_http_headers_and_reveals_no_banner_or_version() {
    let house = House::new();
    let (folder, _door, port) = setup_door(&house);
    let cert = Certificate::load_or_create(folder.path()).unwrap();

    // 1. A valid WebSocket upgrade pre-auth reveals no Server banner, service name, or version.
    {
        let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let tls = tls_client(tcp, cert.fingerprint, Duration::from_secs(3)).unwrap();
        let req = b"GET / HTTP/1.1\r\nHost: example\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
        let mut left = &req[..];
        while !left.is_empty() {
            let n = tls.write(left).unwrap();
            left = &left[n..];
        }
        let mut buf = [0_u8; 1024];
        let n = tls.read(&mut buf).unwrap();
        let resp = String::from_utf8_lossy(&buf[..n]).to_lowercase();
        assert!(resp.contains("101"), "{resp}");
        assert!(
            !resp.contains("server:"),
            "must not leak Server banner: {resp}"
        );
        assert!(
            !resp.contains("mia"),
            "must not reveal mia pre-auth: {resp}"
        );
        assert!(
            !resp.contains(env!("CARGO_PKG_VERSION")),
            "must not reveal version pre-auth: {resp}"
        );
    }

    // 2. An oversized (> 16 KiB) HTTP header flood before `\r\n\r\n` is cut off immediately.
    {
        let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let tls = tls_client(tcp, cert.fingerprint, Duration::from_secs(3)).unwrap();
        let mut flood = b"GET / HTTP/1.1\r\nHost: example\r\nX-Pad: ".to_vec();
        flood.extend(std::iter::repeat_n(b'A', 32 * 1024));
        flood.extend_from_slice(
            b"\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        );
        let mut wrote_all = true;
        let mut left = &flood[..];
        while !left.is_empty() {
            match tls.write(left) {
                Ok(0) | Err(_) => {
                    wrote_all = false;
                    break;
                }
                Ok(n) => left = &left[n..],
            }
        }
        if wrote_all {
            let mut buf = [0_u8; 512];
            let n = tls.read(&mut buf).unwrap_or(0);
            let resp = String::from_utf8_lossy(&buf[..n]);
            assert!(
                !resp.contains("101"),
                "oversized pre-auth HTTP headers must never upgrade: {resp}"
            );
        }
    }
}

#[test]
fn rapid_sub_connections_advance_last_seen_without_rewriting_remote_json_each_time() {
    let house = House::new();
    let (folder, door, port) = setup_door(&house);
    let code = door
        .change(RemoteChange::PairDevice {
            address: Some(format!("127.0.0.1:{port}")),
        })
        .unwrap()
        .pairing
        .unwrap()
        .code;

    let keyring = MemoryKeyring::new();
    let (target, first) = pair_device(&code, "Laptop", &keyring, &build()).unwrap();
    drop(first);

    let paired_seen = door.status().devices[0].last_seen.unwrap();
    let config = folder.path().join("remote.json");
    let written_at_pair = std::fs::read(&config).unwrap();

    thread::sleep(Duration::from_millis(20));
    let sub = call_remote(&target, &keyring, &build()).unwrap();
    drop(sub);

    let latest_seen = door.status().devices[0].last_seen.unwrap();
    assert!(latest_seen > paired_seen);
    assert_eq!(
        std::fs::read(&config).unwrap(),
        written_at_pair,
        "rapid sub-connections must not rewrite remote.json on every dial"
    );

    drop(door);
    let flushed = std::fs::read_to_string(&config).unwrap();
    assert!(flushed.contains(&latest_seen.to_string()), "{flushed}");
}

type RecordedWaits = Arc<std::sync::Mutex<Vec<(Duration, Option<Duration>)>>>;

#[derive(Clone, Default)]
struct FakeCarrier {
    chunk: usize,
    stall: Option<Duration>,
    waits: RecordedWaits,
    hung_up: Arc<AtomicBool>,
}

impl Carrier for FakeCarrier {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        if self.hung_up.load(Relaxed) {
            return Ok(0);
        }
        if let Some(stall) = self.stall {
            let limit = self
                .waits
                .lock()
                .unwrap()
                .last()
                .map(|(reading, _)| *reading);
            if let Some(limit) = limit
                && stall >= limit
            {
                thread::sleep(limit);
                return Err(io::ErrorKind::WouldBlock.into());
            }
            thread::sleep(stall);
        }
        let n = into.len().min(self.chunk);
        into[..n].fill(b'a');
        Ok(n)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        self.waits.lock().unwrap().push((reading, writing));
        Ok(())
    }

    fn hang_up(&self) {
        self.hung_up.store(true, Relaxed);
    }

    fn is_here(&self) -> bool {
        false
    }
}

#[test]
fn pre_auth_carrier_caps_unauthenticated_reads_enforces_deadline_and_lifts_both_once_admitted() {
    // 1. `TcpStream` is a pure non-local, unauthenticated byte `Carrier` by itself.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let accepted = thread::spawn(move || listener.accept().unwrap().0);
    let client_tcp = TcpStream::connect(addr).unwrap();
    let server_tcp = accepted.join().unwrap();
    assert!(!Carrier::is_here(&client_tcp));
    assert!(!Carrier::is_paired_and_encrypted(&client_tcp));
    assert_eq!(Carrier::write(&client_tcp, b"ping").unwrap(), 4);
    let mut ping = [0_u8; 4];
    assert_eq!(Carrier::read(&server_tcp, &mut ping).unwrap(), 4);
    assert_eq!(&ping, b"ping");
    Carrier::hang_up(&client_tcp);
    assert_eq!(Carrier::read(&server_tcp, &mut ping).unwrap_or(0), 0);

    // 2. Before `admit()`, cumulative reads past 16 KiB trigger `hang_up()` and `InvalidData`.
    let fake = FakeCarrier {
        chunk: 4096,
        ..FakeCarrier::default()
    };
    let capped = PreAuthCarrier::new(fake.clone(), Duration::from_secs(5));
    assert!(!capped.is_paired_and_encrypted());
    let mut buf = vec![0_u8; 4096];
    for _ in 0..(MAX_PRE_AUTH_BYTES / 4096) {
        assert_eq!(capped.read(&mut buf).unwrap(), 4096);
    }
    assert!(!fake.hung_up.load(Relaxed));
    let err = capped.read(&mut [0_u8; 1]).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(fake.hung_up.load(Relaxed));

    // 3. Before `admit()`, the pre-auth deadline overrides `wait_at_most` and cuts off stalled peers.
    let stalled_fake = FakeCarrier {
        chunk: 64,
        stall: Some(Duration::from_millis(80)),
        ..FakeCarrier::default()
    };
    let timed = PreAuthCarrier::new(stalled_fake.clone(), Duration::from_millis(40));
    timed
        .wait_at_most(Duration::from_secs(10), Some(Duration::from_secs(10)))
        .unwrap();
    assert!(
        stalled_fake.waits.lock().unwrap().is_empty(),
        "wait_at_most must not relax the active pre-auth deadline"
    );
    let first = timed.read(&mut [0_u8; 16]).unwrap_err();
    assert!(
        matches!(
            first.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
        ),
        "unexpected error: {first:?}"
    );
    thread::sleep(Duration::from_millis(10));
    assert_eq!(
        timed.read(&mut [0_u8; 16]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(
        timed.write(b"late").unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );

    // 4. `admit()` promotes to paired, restores deferred `wait_at_most`, and lifts both limits.
    let live_fake = FakeCarrier {
        chunk: 8192,
        ..FakeCarrier::default()
    };
    let admitted = PreAuthCarrier::new(live_fake.clone(), Duration::from_millis(40));
    admitted
        .wait_at_most(Duration::from_secs(15), Some(Duration::from_secs(10)))
        .unwrap();
    assert_eq!(admitted.read(&mut vec![0_u8; 8192]).unwrap(), 8192);
    admitted.admit();
    assert!(admitted.is_paired_and_encrypted());
    assert_eq!(
        live_fake.waits.lock().unwrap().last().copied(),
        Some((Duration::from_secs(15), Some(Duration::from_secs(10))))
    );
    thread::sleep(Duration::from_millis(60));
    let mut big = vec![0_u8; 8192];
    for _ in 0..16 {
        assert_eq!(admitted.read(&mut big).unwrap(), 8192);
    }
    assert!(!live_fake.hung_up.load(Relaxed));
}
