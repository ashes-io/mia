//! Using mia from another computer: a headless service on one desktop and a window on another.

use std::os::unix::fs::PermissionsExt as _;

use mock_api::{Answer, MockApi};
use serde_json::json;

use crate::{desktop::*, notices::Notices, tools::Tools, work::Work};

#[test]
fn a_window_on_another_desktop_pairs_works_reconnects_and_is_turned_away() {
    let mut service_desk = Desktop::new();
    service_desk.end_display();
    service_desk.unlock_keyring();

    let mock = MockApi::start();
    for (name, value) in Work::environment(&mock) {
        service_desk.set(name, &value);
    }
    let made = service_desk.home().join("made-from-afar");
    let make = json!({
        "command": format!("touch {}", made.display()),
        "description": "Make a file on the service computer",
    });
    mock.agent.push(Answer::new().call("Bash", make));
    mock.agent.push(Answer::new().text("Built on studio."));

    // Headless CLI with no display: off at first, then turned on, then mints a pairing code.
    let status = service_desk.run_headless(&["devices"]);
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(text.contains("off"), "{text}");

    let on =
        service_desk.run_headless(&["devices", "on", "--name", "studio.example", "--port", "0"]);
    assert!(
        on.status.success(),
        "{}",
        String::from_utf8_lossy(&on.stderr)
    );
    let on_text = String::from_utf8_lossy(&on.stdout);
    let listen_addr = on_text
        .split_whitespace()
        .find(|word| word.starts_with("127.0.0.1:"))
        .unwrap_or_else(|| panic!("no listening address in:\n{on_text}"));

    let paired = service_desk.run_headless(&["devices", "pair", "--address", listen_addr]);
    assert!(
        paired.status.success(),
        "{}",
        String::from_utf8_lossy(&paired.stderr)
    );
    let pair_text = String::from_utf8_lossy(&paired.stdout);
    let code = pair_text
        .split_whitespace()
        .find(|word| word.starts_with("mia1-"))
        .unwrap_or_else(|| panic!("no pairing code in:\n{pair_text}"));

    // Second desktop: brand-new client computer with its own home, bus, keyring, and display.
    let mut client_desk = Desktop::new();
    client_desk.unlock_keyring();
    let notices = Notices::on(&client_desk);

    let mut client_mia = client_desk.start(&["--debug"]);
    let mut tools = Tools::on(&client_desk, &["mcp"]);
    tools.wait_for_window(&client_desk);

    // First-start pairing in the client window.
    tools.clicks("Connect to another computer");
    tools.fills(r#"textbox "Name of this device""#, "Laptop");
    tools.fills(r#"textbox "Pairing code""#, code);
    tools.clicks(r#"button "Connect""#);

    // The window restarts onto the remote service; no local service remains on the client desktop.
    let device_file = client_desk.data().join("device.json");
    client_desk.wait_until("saved device target", |_| device_file.exists());
    let mode = std::fs::metadata(&device_file)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    client_desk.wait_until("no local service on client", |d| !d.has_service());
    tools.wait_for_window(&client_desk);
    tools.waits_for("studio.example");

    // Settings -> Name and picture on the client window shows the service's data folder, not the client's.
    tools.clicks(r#"button "Settings""#);
    tools.clicks(r#"tab "Name and picture""#);
    let service_data = service_desk.data().display().to_string();
    let client_data = client_desk.data().display().to_string();
    tools.waits_for(&service_data);
    assert!(!tools.outline().contains(&client_data));
    tools.clicks(r#"button "Leave the settings""#);

    // Headless CLI on the service computer lists the connected Laptop device.
    let listed = service_desk.run_headless(&["devices"]);
    let listed_text = String::from_utf8_lossy(&listed.stdout);
    assert!(listed_text.contains("Laptop"), "{listed_text}");
    assert!(listed_text.contains("connected"), "{listed_text}");

    // Work happens on the service computer; notices appear on the client desktop.
    let service_work = service_desk.folder("studio-work");
    tools.clicks(r#"button "Add a project""#);
    tools.fills(
        r#"textbox "Path of the folder""#,
        service_work.to_str().unwrap(),
    );
    tools.clicks(r#"button "Add project""#);
    tools.clicks(r#"button "Trust it""#);
    tools.clicks(r#"button "studio-work""#);
    tools.waits_for(r#"textbox "What is to be done"#);
    client_desk.open_another();
    tools.fills(r#"textbox "What is to be done"#, "做一个文件");
    tools.does("browser_press", json!({"page": "mia", "key": "Enter"}));

    let allow = r#"button "Allow this once""#;
    tools.waits_for(allow);
    let (notice_title, _) = notices.sees_one();
    assert!(!notice_title.is_empty());
    assert!(!made.exists());
    assert!(!client_desk.home().join("made-from-afar").exists());
    tools.clicks(allow);
    tools.waits_for("Built on studio.");
    assert!(made.exists());
    assert!(!client_desk.home().join("made-from-afar").exists());

    // Closing the client window and starting mia again reconnects automatically without a code.
    client_desk.close(&client_desk.sees_window());
    let _ = client_mia.ends();
    let _reopened = client_desk.start(&["--debug"]);
    tools.wait_for_window(&client_desk);
    tools.waits_for("studio.example");
    tools.waits_for("studio-work");
    assert!(!client_desk.has_service());

    // Turning Laptop away from the headless CLI disconnects the open remote window immediately.
    let turned_away = service_desk.run_headless(&["devices", "turn-away", "Laptop"]);
    assert!(
        turned_away.status.success(),
        "{}",
        String::from_utf8_lossy(&turned_away.stderr)
    );
    tools.waits_for("Work on this computer");

    // Switching back to working on this computer forgets the remote target cleanly.
    tools.clicks("Work on this computer");
    client_desk.wait_until("device target removed", |_| !device_file.exists());
    tools.wait_for_window(&client_desk);

    let off = service_desk.run_headless(&["devices", "off"]);
    assert!(off.status.success());
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CrossContainerSetup {
    service_ip: String,
    tls_port: u16,
    fingerprint: String,
    valid_code: String,
    relay_code_template: String,
    expired_port: u16,
    expired_code: String,
    proxy_direct_port: u16,
    proxy_tunnel_port: u16,
    proxy_code_raw: String,
}

/// Runs inside the headless service container (`scripts/check-remote`).
#[test]
#[ignore = "started inside a separate container by scripts/check-remote"]
fn serve_remote_container() {
    use mia_domain::RemoteChange;
    use mia_link::{Build, Heard, RemoteDoor, Windows};
    use std::{
        fs,
        net::{TcpListener, TcpStream},
        path::PathBuf,
        thread,
        time::Duration,
    };

    let shared = PathBuf::from(std::env::var("MIA_REMOTE_SHARED").unwrap());
    let ip_path = shared.join("svc-ip");
    let ip_deadline = std::time::Instant::now() + Duration::from_secs(15);
    let service_ip = loop {
        if let Ok(ip) = std::env::var("MIA_REMOTE_SVC_IP")
            && !ip.trim().is_empty()
        {
            break ip.trim().to_owned();
        }
        if let Ok(ip) = fs::read_to_string(&ip_path)
            && !ip.trim().is_empty()
        {
            break ip.trim().to_owned();
        }
        assert!(
            std::time::Instant::now() < ip_deadline,
            "timed out waiting for svc-ip"
        );
        thread::sleep(Duration::from_millis(25));
    };

    let mut service_desk = Desktop::new();
    service_desk.end_display();
    service_desk.unlock_keyring();

    let mock = MockApi::start();
    for (name, value) in Work::environment(&mock) {
        service_desk.set(name, &value);
    }
    let made = service_desk.home().join("container-turn-1");
    let make = json!({
        "command": format!("touch {}", made.display()),
        "description": "Make a file during turn 1",
    });
    mock.agent.push(Answer::new().call("Bash", make));
    mock.agent.push(Answer::new().text("First turn finished."));
    mock.agent
        .push(Answer::new().text("Second message arrived once."));

    // 1. Main headless TLS service on port 7443.
    let on = service_desk.run_headless(&[
        "devices",
        "on",
        "--name",
        "studio.example",
        "--port",
        "7443",
    ]);
    assert!(
        on.status.success(),
        "{}",
        String::from_utf8_lossy(&on.stderr)
    );
    let on_out = String::from_utf8_lossy(&on.stdout);
    let fingerprint = on_out
        .lines()
        .find_map(|l| l.strip_prefix("certificate: "))
        .expect("certificate fingerprint in status")
        .trim()
        .to_owned();

    let pair1 = service_desk.run_headless(&[
        "devices",
        "pair",
        "--address",
        &format!("{service_ip}:7443"),
    ]);
    assert!(pair1.status.success());
    let valid_code = String::from_utf8_lossy(&pair1.stdout)
        .lines()
        .next()
        .unwrap()
        .trim()
        .to_owned();

    // 2. Separate RemoteDoor on port 7444 with a 150ms code lifetime to verify expired codes across containers.
    let exp_dir = tempfile::tempdir().unwrap();
    let exp_run = exp_dir.path().join("run");
    fs::create_dir_all(&exp_run).unwrap();
    let exp_windows = Windows::admit(&exp_run, Build::of_this_program().unwrap(), |_: Heard| {})
        .expect("admit windows for expiry check");
    let exp_door = RemoteDoor::with_limits(
        &exp_dir.path().join("remote"),
        Build::of_this_program().unwrap(),
        exp_windows.doorway(),
        Duration::from_secs(3),
        Duration::from_millis(150),
    )
    .unwrap();
    exp_door.change(RemoteChange::SetPort(7444)).unwrap();
    exp_door.change(RemoteChange::SetEnabled(true)).unwrap();
    let exp_status = exp_door
        .change(RemoteChange::PairDevice {
            address: Some(format!("{service_ip}:7444")),
        })
        .unwrap();
    let expired_code = exp_status.pairing.unwrap().code;
    thread::sleep(Duration::from_millis(250));

    // 3. Second headless mia instance in --proxy mode on 127.0.0.1:7480, fronted by a tunnel on :7481.
    let proxy_data = service_desk.home().join("proxy-mia");
    let proxy_data_str = proxy_data.to_str().unwrap();
    let proxy_on = service_desk.run_headless(&[
        "--data",
        proxy_data_str,
        "devices",
        "on",
        "--proxy",
        "--name",
        "proxy.example",
        "--port",
        "7480",
    ]);
    assert!(
        proxy_on.status.success(),
        "{}",
        String::from_utf8_lossy(&proxy_on.stderr)
    );
    let proxy_pair = service_desk.run_headless(&[
        "--data",
        proxy_data_str,
        "devices",
        "pair",
        "--address",
        "127.0.0.1:7480",
    ]);
    assert!(proxy_pair.status.success());
    let proxy_code_raw = String::from_utf8_lossy(&proxy_pair.stdout)
        .lines()
        .next()
        .unwrap()
        .trim()
        .to_owned();

    // Forward 0.0.0.0:7481 -> 127.0.0.1:7480 inside the service container (simulating an SSH/proxy backend).
    let proxy_front = TcpListener::bind("0.0.0.0:7481").unwrap();
    thread::spawn(move || {
        for incoming in proxy_front.incoming().flatten() {
            if let Ok(backend) = TcpStream::connect("127.0.0.1:7480") {
                pump_bidirectional(incoming, backend);
            }
        }
    });

    // Also allow the client container to request one fresh code minted for its local relay port.
    let relay_req = shared.join("want-relay-port");
    let relay_resp = shared.join("relay-code");

    let setup = CrossContainerSetup {
        service_ip,
        tls_port: 7443,
        fingerprint,
        valid_code,
        relay_code_template: String::new(),
        expired_port: 7444,
        expired_code,
        proxy_direct_port: 7480,
        proxy_tunnel_port: 7481,
        proxy_code_raw,
    };
    let tmp = shared.join(".setup.json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&setup).unwrap()).unwrap();
    fs::rename(&tmp, shared.join("setup.json")).unwrap();

    let done = shared.join("done");
    let mut minted_relay = false;
    while !done.exists() {
        if !minted_relay && let Ok(port_text) = fs::read_to_string(&relay_req) {
            let addr = format!("127.0.0.1:{}", port_text.trim());
            let out = service_desk.run_headless(&["devices", "pair", "--address", &addr]);
            assert!(out.status.success());
            let code = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap()
                .trim()
                .to_owned();
            fs::write(shared.join(".relay-code.tmp"), code).unwrap();
            fs::rename(shared.join(".relay-code.tmp"), &relay_resp).unwrap();
            minted_relay = true;
        }
        if shared.join("check-requests").exists() && !shared.join("requests-count").exists() {
            let follow_ups = mock
                .agent
                .requests()
                .into_iter()
                .filter(|r| r.mentions("Follow up after break"))
                .count();
            fs::write(shared.join("requests-count"), follow_ups.to_string()).unwrap();
        }
        let _ = (&exp_windows, &exp_door);
        thread::sleep(Duration::from_millis(50));
    }
}

/// Runs inside the separate client container (`scripts/check-remote`), reaching the service
/// container exclusively over the offline Docker bridge network.
#[test]
#[ignore = "started inside a separate container by scripts/check-remote"]
fn verify_from_another_container() {
    use mia_keyring::MemoryKeyring;
    use mia_link::{Build, ConnectError, pair_device, remote::tls_client};
    use std::{
        fs,
        net::{Shutdown, TcpListener, TcpStream},
        path::PathBuf,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        },
        thread,
        time::{Duration, Instant},
    };

    let shared = PathBuf::from(std::env::var("MIA_REMOTE_SHARED").unwrap());
    let setup_path = shared.join("setup.json");
    let deadline = Instant::now() + Duration::from_secs(60);
    while !setup_path.exists() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for service container"
        );
        thread::sleep(Duration::from_millis(50));
    }
    let setup: CrossContainerSetup =
        serde_json::from_slice(&fs::read(&setup_path).unwrap()).unwrap();
    let tls_addr = format!("{}:{}", setup.service_ip, setup.tls_port);
    let fp_bytes = decode_hex_32(&setup.fingerprint);

    let mut client_desk = Desktop::new();
    client_desk.unlock_keyring();
    let probe_keyring = MemoryKeyring::new();
    let build = Build::of_this_program().unwrap();

    // 1. Web-page Origin header over TLS across containers -> HTTP 403 Forbidden.
    {
        let tcp = TcpStream::connect(&tls_addr).unwrap();
        let tls = tls_client(tcp, fp_bytes, Duration::from_secs(5)).unwrap();
        let req = b"GET / HTTP/1.1\r\nHost: studio.example\r\nOrigin: https://evil.example\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
        write_all_carrier(&*tls, req);
        let mut resp = [0_u8; 256];
        let n = tls.read(&mut resp).unwrap_or(0);
        let head = String::from_utf8_lossy(&resp[..n]);
        assert!(
            head.contains("403"),
            "expected 403 for Origin header, got: {head}"
        );
    }

    // 2. Oversized (> 4 KiB) pre-auth WebSocket frame over TLS across containers -> dropped pre-auth.
    {
        let tcp = TcpStream::connect(&tls_addr).unwrap();
        let tls = tls_client(tcp, fp_bytes, Duration::from_secs(5)).unwrap();
        let req = b"GET / HTTP/1.1\r\nHost: studio.example\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
        write_all_carrier(&*tls, req);
        let mut buf = [0_u8; 1024];
        let n = tls.read(&mut buf).unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).contains("101"));
        // Read the server's small Challenge frame first, then send a 16 KiB binary frame (> 4 KiB cap).
        let _ = tls.read(&mut buf);
        let mut huge = vec![0x82, 0xFE, 0x40, 0x00, 0, 0, 0, 0];
        huge.extend(std::iter::repeat_n(b'X', 16 * 1024));
        let _ = write_all_carrier_res(&*tls, &huge);
        // The server refuses / closes without admitting.
        let after = tls.read(&mut buf);
        if let Ok(read_n) = after
            && read_n > 0
        {
            // Close frame (opcode 8 -> 0x88) or EOF, never Admitted.
            assert!(
                !String::from_utf8_lossy(&buf[..read_n]).contains("Admitted"),
                "oversized pre-auth frame must never be admitted"
            );
        }
    }

    // 3. Foreign certificate (tampered fingerprint in code) -> UntrustedCertificate before sending secret.
    {
        let mut wrong_fp = fp_bytes;
        wrong_fp[0] ^= 0xff;
        let bad_fp_code =
            rewrite_code_field(&setup.valid_code, None, Some(&encode_hex(&wrong_fp)), None);
        let err = pair_device(&bad_fp_code, "Laptop", &probe_keyring, &build)
            .err()
            .expect("foreign certificate must fail");
        assert!(
            matches!(err, ConnectError::UntrustedCertificate),
            "expected UntrustedCertificate, got {err:?}"
        );
    }

    // 4. Wrong pairing secret -> CodeRejected; expired pairing code -> CodeRejected.
    {
        let wrong_secret_code = rewrite_code_field(
            &setup.valid_code,
            None,
            None,
            Some("00000000000000000000000000000000"),
        );
        let err = pair_device(&wrong_secret_code, "Laptop", &probe_keyring, &build)
            .err()
            .expect("wrong code must fail");
        assert!(matches!(err, ConnectError::CodeRejected), "got {err:?}");

        let exp_err = pair_device(&setup.expired_code, "Laptop", &probe_keyring, &build)
            .err()
            .expect("expired code must fail");
        assert!(
            matches!(exp_err, ConnectError::CodeRejected),
            "got {exp_err:?}"
        );
    }

    // 5. Valid pairing across containers, followed by attempting to reuse the same code -> CodeRejected.
    {
        let (_, caller) =
            pair_device(&setup.valid_code, "CLI-Check", &probe_keyring, &build).unwrap();
        drop(caller);
        let reused = pair_device(&setup.valid_code, "Second", &probe_keyring, &build)
            .err()
            .expect("reused code must fail");
        assert!(
            matches!(reused, ConnectError::CodeRejected),
            "got {reused:?}"
        );
    }

    // 6. Local proxy mode (--proxy): direct container-to-container access to :7480 is refused
    //    (bound strictly to 127.0.0.1 in service container), while tunneling through :7481 works.
    {
        let direct = TcpStream::connect_timeout(
            &format!("{}:{}", setup.service_ip, setup.proxy_direct_port)
                .parse()
                .unwrap(),
            Duration::from_secs(2),
        );
        assert!(
            direct.is_err(),
            "proxy mode must never listen on non-loopback network interfaces"
        );

        let local_tunnel = TcpListener::bind("127.0.0.1:0").unwrap();
        let tunnel_port = local_tunnel.local_addr().unwrap().port();
        let remote_proxy = format!("{}:{}", setup.service_ip, setup.proxy_tunnel_port);
        thread::spawn(move || {
            for incoming in local_tunnel.incoming().flatten() {
                if let Ok(upstream) = TcpStream::connect(&remote_proxy) {
                    pump_bidirectional(incoming, upstream);
                }
            }
        });
        let tunneled_code = rewrite_code_field(
            &setup.proxy_code_raw,
            Some(&format!("127.0.0.1:{tunnel_port}")),
            None,
            None,
        );
        let proxy_client_data = client_desk.home().join("proxy-client");
        let connected = client_desk.run_headless(&[
            "--data",
            proxy_client_data.to_str().unwrap(),
            "connect",
            &tunneled_code,
            "--name",
            "TunneledLaptop",
        ]);
        assert!(
            connected.status.success(),
            "{}",
            String::from_utf8_lossy(&connected.stderr)
        );
    }

    // 7. Delayed, lossy, narrow link + connection broken right in the middle of a turn,
    //    using the real `mia` window on the client container's virtual desktop.
    {
        let relay_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let relay_port = relay_listener.local_addr().unwrap().port();
        fs::write(shared.join("want-relay-port"), relay_port.to_string()).unwrap();
        let relay_code_path = shared.join("relay-code");
        while !relay_code_path.exists() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for relay code"
            );
            thread::sleep(Duration::from_millis(50));
        }
        let relay_code = fs::read_to_string(&relay_code_path).unwrap();

        let pause_accept = Arc::new(AtomicBool::new(false));
        let drop_next = Arc::new(AtomicUsize::new(0));
        let active_sockets: Arc<Mutex<Vec<TcpStream>>> = Arc::new(Mutex::new(Vec::new()));
        {
            let pause = pause_accept.clone();
            let drops = drop_next.clone();
            let active = active_sockets.clone();
            let upstream_addr = tls_addr.clone();
            thread::spawn(move || {
                for incoming in relay_listener.incoming().flatten() {
                    if pause.load(Relaxed) {
                        let _ = incoming.shutdown(Shutdown::Both);
                        continue;
                    }
                    if drops
                        .try_update(Relaxed, Relaxed, |n| (n > 0).then(|| n - 1))
                        .is_ok()
                    {
                        // Simulate a lost reconnect handshake on a lossy network.
                        let _ = incoming.shutdown(Shutdown::Both);
                        continue;
                    }
                    let Ok(upstream) = TcpStream::connect(&upstream_addr) else {
                        continue;
                    };
                    if let (Ok(c1), Ok(c2)) = (incoming.try_clone(), upstream.try_clone()) {
                        let mut guard = active.lock().unwrap();
                        guard.push(c1);
                        guard.push(c2);
                    }
                    pump_narrow_delayed(incoming, upstream);
                }
            });
        }

        let paired_cli =
            client_desk.run_headless(&["connect", relay_code.trim(), "--name", "SlowLinkLaptop"]);
        assert!(
            paired_cli.status.success(),
            "{}",
            String::from_utf8_lossy(&paired_cli.stderr)
        );

        let _window = client_desk.start(&["--debug"]);
        let mut tools = Tools::on(&client_desk, &["mcp"]);
        tools.wait_for_window(&client_desk);
        tools.waits_for("studio.example");

        tools.clicks(r#"button "Add a project""#);
        tools.fills(r#"textbox "Path of the folder""#, "/tmp");
        tools.clicks(r#"button "Add project""#);
        tools.clicks(r#"button "Trust it""#);
        tools.clicks(r#"button "tmp""#);
        tools.waits_for(r#"textbox "What is to be done"#);
        tools.fills(
            r#"textbox "What is to be done"#,
            "Begin across narrow bridge",
        );
        tools.does("browser_press", json!({"page": "mia", "key": "Enter"}));

        let allow = r#"button "Allow this once""#;
        tools.waits_for(allow);

        // Sever the TCP connection right in the middle of the turn!
        pause_accept.store(true, Relaxed);
        for sock in active_sockets.lock().unwrap().drain(..) {
            let _ = sock.shutdown(Shutdown::Both);
        }
        tools.waits_for("reconnecting");

        // Approve the tool call WHILE disconnected (queued via DoOnce store-and-forward).
        tools.clicks(allow);
        tools.waits_for("waiting)…");

        // Drop the first two reconnect attempts (lossy line), then let the line recover.
        drop_next.store(2, Relaxed);
        pause_accept.store(false, Relaxed);

        tools.waits_for("First turn finished.");

        // Now cut the line once more, send a user message while offline, and verify it is
        // neither lost nor duplicated when the line returns.
        pause_accept.store(true, Relaxed);
        for sock in active_sockets.lock().unwrap().drain(..) {
            let _ = sock.shutdown(Shutdown::Both);
        }
        tools.waits_for("reconnecting");
        tools.fills(r#"textbox "Message"#, "Follow up after break");
        tools.does("browser_press", json!({"page": "mia", "key": "Enter"}));
        tools.waits_for("waiting)…");

        drop_next.store(1, Relaxed);
        pause_accept.store(false, Relaxed);
        tools.waits_for("Second message arrived once.");

        fs::write(shared.join("check-requests"), "1").unwrap();
        let count_path = shared.join("requests-count");
        while !count_path.exists() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for request count"
            );
            thread::sleep(Duration::from_millis(50));
        }
        let follow_up_count: usize = fs::read_to_string(&count_path)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(
            follow_up_count, 1,
            "user message sent across a broken link must arrive once, not 0 or >1 times"
        );
    }

    // 8. Too many failed attempts across containers -> TooManyAttempts throttle.
    {
        let wrong_secret_code = rewrite_code_field(
            &setup.valid_code,
            None,
            None,
            Some("ffffffffffffffffffffffffffffffff"),
        );
        let mut saw_throttled = false;
        for _ in 0..8 {
            if let Err(ConnectError::TooManyAttempts) =
                pair_device(&wrong_secret_code, "BruteForce", &probe_keyring, &build)
            {
                saw_throttled = true;
                break;
            }
        }
        assert!(
            saw_throttled,
            "repeated failed attempts must hit TooManyAttempts"
        );
    }
}

fn pump_bidirectional(a: std::net::TcpStream, b: std::net::TcpStream) {
    use std::{io, thread};
    let (Ok(mut a_read), Ok(mut b_read)) = (a.try_clone(), b.try_clone()) else {
        return;
    };
    let (mut a_write, mut b_write) = (a, b);
    thread::spawn(move || {
        let _ = io::copy(&mut a_read, &mut b_write);
        let _ = b_write.shutdown(std::net::Shutdown::Both);
    });
    thread::spawn(move || {
        let _ = io::copy(&mut b_read, &mut a_write);
        let _ = a_write.shutdown(std::net::Shutdown::Both);
    });
}

fn pump_narrow_delayed(a: std::net::TcpStream, b: std::net::TcpStream) {
    use std::{
        io::{Read as _, Write as _},
        net::Shutdown,
        thread,
        time::Duration,
    };
    let (Ok(a_read), Ok(b_read)) = (a.try_clone(), b.try_clone()) else {
        return;
    };
    let trickle = |mut src: std::net::TcpStream, mut dst: std::net::TcpStream| {
        thread::spawn(move || {
            let mut buf = [0_u8; 512];
            while let Ok(n) = src.read(&mut buf) {
                if n == 0 {
                    break;
                }
                thread::sleep(Duration::from_millis(8));
                if dst.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            let _ = dst.shutdown(Shutdown::Both);
        });
    };
    trickle(a_read, b);
    trickle(b_read, a);
}

fn write_all_carrier(carrier: &dyn mia_link::Carrier, bytes: &[u8]) {
    write_all_carrier_res(carrier, bytes).unwrap();
}

fn write_all_carrier_res(carrier: &dyn mia_link::Carrier, mut bytes: &[u8]) -> std::io::Result<()> {
    while !bytes.is_empty() {
        let n = carrier.write(bytes)?;
        bytes = &bytes[n..];
    }
    Ok(())
}

fn decode_hex_32(hex: &str) -> [u8; 32] {
    let clean: String = hex.chars().filter(char::is_ascii_hexdigit).collect();
    assert_eq!(clean.len(), 64, "invalid fingerprint hex: {hex}");
    let mut out = [0_u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16).unwrap();
    }
    out
}

fn encode_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn rewrite_code_field(
    code: &str,
    new_addr: Option<&str>,
    new_fp: Option<&str>,
    new_secret: Option<&str>,
) -> String {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let raw = code.trim().strip_prefix("mia1-").unwrap();
    let mut payload: serde_json::Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
    if let Some(a) = new_addr {
        payload["a"] = serde_json::Value::String(a.to_owned());
    }
    if let Some(f) = new_fp {
        payload["f"] = serde_json::Value::String(f.to_owned());
    }
    if let Some(s) = new_secret {
        payload["s"] = serde_json::Value::String(s.to_owned());
    }
    format!(
        "mia1-{}",
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap())
    )
}
