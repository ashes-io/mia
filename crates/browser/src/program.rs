//! Finding a browser on this machine and starting it.

#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    env,
    fs::{self, File},
    io::{self, PipeReader, PipeWriter},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};
#[cfg(any(windows, test))]
use std::{
    io::{BufRead as _, BufReader, Read, Write},
    net::{Shutdown, TcpStream},
    sync::{Arc, Mutex, PoisonError},
};
#[cfg(windows)]
use std::{os::windows::process::CommandExt as _, thread, time::Duration, time::Instant};

#[cfg(unix)]
use command_fds::{CommandFdExt as _, FdMapping};
#[cfg(unix)]
use rustix::process::{Pid, Resource, Rlimit, prlimit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(any(windows, test))]
use tungstenite::{
    Message as WsMessage, WebSocket,
    client::client_with_config,
    protocol::{Role, WebSocketConfig},
};

#[cfg(any(windows, test))]
use crate::run::spawn;

/// A Chrome, Chromium or relative that mia can run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    pub path: PathBuf,
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// Named by the user.
    Chosen,
    /// Found among the programs of this machine.
    Installed,
    /// A copy of Chrome for Testing that mia fetched.
    Downloaded { version: String },
}

/// Why there is no browser to open pages in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum NoBrowser {
    #[error("no browser is installed; looked for {}", .looked_for.join(", "))]
    NotFound { looked_for: Vec<String> },
    #[error("the browser chosen in the settings is not at {}", .0.display())]
    ChosenMissing(PathBuf),
    /// This system does not let the browser lock its pages in, and it does not run without.
    #[error(
        "the browser cannot build its sandbox on this system, and does not run without: {said}"
    )]
    NoSandbox { said: String },
    #[error("the browser did not start: {said}")]
    Failed { said: String },
}

/// The names under which browsers are installed, in the order in which they are preferred.
#[cfg(unix)]
const NAMES: [&str; 10] = [
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "microsoft-edge-stable",
    "microsoft-edge",
    "brave-browser",
    "brave",
    "vivaldi-stable",
    "vivaldi",
];

#[cfg(any(windows, test))]
const WINDOWS_NAMES: [&str; 4] = ["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe"];

#[cfg(any(windows, test))]
const WINDOWS_SUBPATHS: [&str; 5] = [
    r"Google\Chrome\Application\chrome.exe",
    r"Chromium\Application\chrome.exe",
    r"Microsoft\Edge\Application\msedge.exe",
    r"BraveSoftware\Brave-Browser\Application\brave.exe",
    r"Vivaldi\Application\vivaldi.exe",
];

#[cfg(unix)]
const FLAGS: [&str; 18] = [
    "--remote-debugging-pipe",
    "--ozone-platform=wayland",
    // The private display takes pictures from memory, so drawing them elsewhere gains nothing.
    "--disable-gpu",
    "--no-startup-window",
    "--no-first-run",
    "--no-default-browser-check",
    // Nothing happens that no page asked for.
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-component-extensions-with-background-pages",
    "--disable-sync",
    "--disable-features=Translate,MediaRouter",
    // It has nobody to ask or to tell but mia.
    "--disable-hang-monitor",
    "--disable-prompt-on-repost",
    "--hide-crash-restore-bubble",
    // The profile stays readable whether or not a keyring is there.
    "--password-store=basic",
    // A press right after a page appeared counts.
    "--allow-pre-commit-input",
    // Pages that are not in front go on working for the agent.
    "--disable-renderer-backgrounding",
    "--disable-backgrounding-occluded-windows",
];

#[cfg(windows)]
const WINDOWS_FLAGS: [&str; 18] = [
    "--headless=new",
    "--remote-debugging-port=0",
    "--disable-gpu",
    "--no-startup-window",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-component-extensions-with-background-pages",
    "--disable-sync",
    "--disable-features=Translate,MediaRouter",
    "--disable-hang-monitor",
    "--disable-prompt-on-repost",
    "--hide-crash-restore-bubble",
    "--password-store=basic",
    "--allow-pre-commit-input",
    "--disable-renderer-backgrounding",
    "--disable-backgrounding-occluded-windows",
];

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// A program that has been started, with the two ends of its DevTools protocol.
pub struct Started {
    pub child: Child,
    pub commands: PipeWriter,
    pub messages: PipeReader,
}

impl Program {
    /// The first installed browser.
    #[cfg(unix)]
    pub(crate) fn installed() -> Option<Self> {
        let folders = env::var_os("PATH").unwrap_or_default();
        let folders: Vec<_> = env::split_paths(&folders).collect();
        let places = NAMES
            .iter()
            .flat_map(|name| folders.iter().map(move |folder| folder.join(name)));
        let path = places.into_iter().find(|path| path.is_file())?;
        Some(Self {
            path,
            source: Source::Installed,
        })
    }

    #[cfg(windows)]
    pub(crate) fn installed() -> Option<Self> {
        let path_folders: Vec<PathBuf> = env::var_os("PATH")
            .map(|paths| env::split_paths(&paths).collect())
            .unwrap_or_default();
        let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(env::var_os)
            .map(PathBuf::from)
            .collect();
        let path = find_installed_windows(&path_folders, &roots)?;
        Some(Self {
            path,
            source: Source::Installed,
        })
    }

    #[cfg(unix)]
    pub(crate) fn not_found() -> NoBrowser {
        NoBrowser::NotFound {
            looked_for: NAMES.map(Into::into).into(),
        }
    }

    #[cfg(windows)]
    pub(crate) fn not_found() -> NoBrowser {
        NoBrowser::NotFound {
            looked_for: WINDOWS_NAMES.map(Into::into).into(),
        }
    }

    /// Starts the program on a display, with everything it keeps in `folder`.
    #[cfg(unix)]
    pub(crate) fn start(&self, folder: &Path, display: UnixStream) -> io::Result<Started> {
        let profile = folder.join("profile");
        restrain(&profile)?;
        forget_crashes(folder);
        let (theirs_in, commands) = io::pipe()?;
        let (messages, theirs_out) = io::pipe()?;
        let given = [theirs_in.into(), theirs_out.into(), display.into()];
        let mappings = (3..).zip(given).map(|(child_fd, parent_fd)| FdMapping {
            parent_fd,
            child_fd,
        });

        let mut command = Command::new(&self.path);
        command
            .args(FLAGS)
            .arg(format!("--user-data-dir={}", profile.display()))
            .env("WAYLAND_SOCKET", "5")
            // The user's own desktop stays out of reach.
            .env("WAYLAND_DISPLAY", "none")
            .env_remove("DISPLAY")
            .env("DBUS_SESSION_BUS_ADDRESS", "disabled:")
            // It would put reports of crashes beside those of the user's own browser.
            .env("CHROME_CONFIG_HOME", crashes(folder))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(log(folder))?)
            .fd_mappings(mappings.collect())
            .map_err(io::Error::other)?;
        let child = command.spawn()?;

        // A dump of the memory would hold what the user typed. At this size none is written, not
        // even by a program that the system pipes dumps to.
        let none = Rlimit {
            current: Some(1),
            maximum: Some(1),
        };
        let _ = prlimit(Pid::from_child(&child).into(), Resource::Core, none);
        Ok(Started {
            child,
            commands,
            messages,
        })
    }

    /// Starts headless Chromium on Windows and bridges its DevTools WebSocket into pipes.
    #[cfg(windows)]
    pub(crate) fn start(&self, folder: &Path, _display: ()) -> io::Result<Started> {
        let profile = folder.join("profile");
        restrain(&profile)?;
        forget_crashes(folder);
        let active_port = profile.join("DevToolsActivePort");
        let _ = fs::remove_file(&active_port);

        let mut command = Command::new(&self.path);
        command
            .args(WINDOWS_FLAGS)
            .arg(format!("--user-data-dir={}", profile.display()))
            .env("CHROME_CONFIG_HOME", crashes(folder))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(log(folder))?)
            .creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn()?;

        let deadline = Instant::now() + START_TIMEOUT;
        let (tcp, url) = loop {
            if let Ok(contents) = fs::read_to_string(&active_port)
                && let Some((port, ws_path)) = parse_active_port(&contents)
                && let Ok(stream) = TcpStream::connect(("127.0.0.1", port))
            {
                break (stream, format!("ws://127.0.0.1:{port}{ws_path}"));
            }
            if child.try_wait()?.is_some() {
                let said = read_log_lines(folder);
                return Err(io::Error::other(if said.is_empty() {
                    "the browser exited before opening DevToolsActivePort".to_owned()
                } else {
                    said
                }));
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "It has not answered for {} seconds.",
                        START_TIMEOUT.as_secs()
                    ),
                ));
            }
            thread::sleep(Duration::from_millis(20));
        };

        match bridge_cdp_websocket(tcp, &url) {
            Ok((commands, messages)) => Ok(Started {
                child,
                commands,
                messages,
            }),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }
}

#[cfg(any(windows, test))]
fn find_installed_windows(path_folders: &[PathBuf], roots: &[PathBuf]) -> Option<PathBuf> {
    let from_path = WINDOWS_NAMES
        .iter()
        .flat_map(|name| path_folders.iter().map(move |folder| folder.join(name)));
    let from_roots = WINDOWS_SUBPATHS
        .iter()
        .flat_map(|subpath| roots.iter().map(move |root| root.join(subpath)));
    from_path.chain(from_roots).find(|path| path.is_file())
}

#[cfg(any(windows, test))]
fn parse_active_port(contents: &str) -> Option<(u16, String)> {
    let mut lines = contents.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let ws_path = lines.next()?.trim();
    if port == 0 || !ws_path.starts_with('/') {
        return None;
    }
    Some((port, ws_path.to_owned()))
}

#[cfg(any(windows, test))]
fn bridge_cdp_websocket(tcp: TcpStream, url: &str) -> io::Result<(PipeWriter, PipeReader)> {
    const MAX_CDP_MESSAGE: usize = 128 << 20;

    struct WsMouth(Arc<Mutex<TcpStream>>);

    impl Read for WsMouth {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::WouldBlock.into())
        }
    }

    impl Write for WsMouth {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let mut stream = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            Write::write(&mut *stream, buf)
        }

        fn flush(&mut self) -> io::Result<()> {
            let mut stream = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            Write::flush(&mut *stream)
        }
    }

    struct WsEar {
        reader: TcpStream,
        raw_writer: Arc<Mutex<TcpStream>>,
        ws_writer: Arc<Mutex<WebSocket<WsMouth>>>,
        handshaking: bool,
    }

    impl Read for WsEar {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            Read::read(&mut self.reader, buf)
        }
    }

    impl Write for WsEar {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.handshaking {
                let mut stream = self
                    .raw_writer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                Write::write(&mut *stream, buf)
            } else {
                let mut ws = self
                    .ws_writer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                ws.get_mut().write_all(buf)?;
                Ok(buf.len())
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.handshaking {
                let mut stream = self
                    .raw_writer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                Write::flush(&mut *stream)
            } else {
                let mut ws = self
                    .ws_writer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                ws.get_mut().flush()
            }
        }
    }

    let _ = tcp.set_nodelay(true);
    let raw_writer = Arc::new(Mutex::new(tcp.try_clone()?));
    let shutdown_tcp = tcp.try_clone()?;
    let config = WebSocketConfig::default()
        .write_buffer_size(0)
        .max_message_size(Some(MAX_CDP_MESSAGE))
        .max_frame_size(Some(MAX_CDP_MESSAGE));
    let ws_writer = Arc::new(Mutex::new(WebSocket::from_raw_socket(
        WsMouth(raw_writer.clone()),
        Role::Client,
        Some(config),
    )));
    let ear = WsEar {
        reader: tcp,
        raw_writer,
        ws_writer: ws_writer.clone(),
        handshaking: true,
    };
    let (mut ws_reader, _) =
        client_with_config(url, ear, Some(config)).map_err(io::Error::other)?;
    ws_reader.get_mut().handshaking = false;

    let (commands_rx, commands) = io::pipe()?;
    let (messages, mut messages_tx) = io::pipe()?;

    spawn("browser ws-write", move || {
        let mut reader = BufReader::new(commands_rx);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            match reader.read_until(0, &mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if bytes.last() == Some(&0) {
                        bytes.pop();
                    }
                    let Ok(text) = String::from_utf8(bytes.clone()) else {
                        continue;
                    };
                    let mut ws = ws_writer.lock().unwrap_or_else(PoisonError::into_inner);
                    if ws.send(WsMessage::Text(text.into())).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = shutdown_tcp.shutdown(Shutdown::Both);
    });

    spawn("browser ws-read", move || {
        while let Ok(message) = ws_reader.read() {
            let payload: &[u8] = match &message {
                WsMessage::Text(text) => text.as_bytes(),
                WsMessage::Binary(bytes) => bytes,
                WsMessage::Ping(_) | WsMessage::Pong(_) | WsMessage::Frame(_) => continue,
                WsMessage::Close(_) => break,
            };
            if messages_tx.write_all(payload).is_err() || messages_tx.write_all(&[0]).is_err() {
                break;
            }
        }
    });

    Ok((commands, messages))
}

/// Deletes reports of crashes, which hold parts of the memory.
pub fn forget_crashes(folder: &Path) {
    // There may be none.
    let _ = fs::remove_dir_all(crashes(folder));
}

fn crashes(folder: &Path) -> PathBuf {
    folder.join("crashes")
}

fn read_log_lines(folder: &Path) -> String {
    let said = fs::read(log(folder)).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    let first = said.lines().take(5).collect::<Vec<_>>();
    first.join("\n")
}

/// Why the program that was just started in `folder` has ended.
#[cfg(unix)]
pub fn failure(folder: &Path) -> NoBrowser {
    let said = read_log_lines(folder);
    // The browser's words are for people. Whether a sandbox is possible is asked of the system.
    let sandbox = Command::new("unshare")
        .args(["--user", "--map-current-user", "true"])
        .stderr(Stdio::null())
        .status();
    match sandbox {
        Ok(status) if !status.success() => NoBrowser::NoSandbox { said },
        _ => NoBrowser::Failed { said },
    }
}

#[cfg(windows)]
pub fn failure(folder: &Path) -> NoBrowser {
    NoBrowser::Failed {
        said: read_log_lines(folder),
    }
}

fn log(folder: &Path) -> PathBuf {
    folder.join("browser.log")
}

/// Switches off what the browser cannot be told in another way: addresses that leave the web, for
/// other programs or for the browser's own settings, windows of the desktop for files and
/// printers, and whatever else it does beside showing pages.
fn restrain(profile: &Path) -> io::Result<()> {
    let own = json!({
        "policy": {
            "url_blocklist": ["*", "chrome://*", "devtools://*"],
            "url_allowlist": ["http://*", "https://*", "about:*", "blob:*", "data:*"],
        },
        "printing": { "enabled": false },
        // Going on where one left off, which keeps cookies that end with the session. There are no
        // pages to go on with, because the browser ends after the last.
        "session": { "restore_on_startup": 1 },
        // Pages that nobody has opened yet.
        "net": { "network_prediction_options": 2 },
        // Offers to keep passwords, addresses and cards.
        "credentials_enable_service": false,
        "autofill": { "profile_enabled": false, "credit_card_enabled": false },
    });
    set(&profile.join("Default/Preferences"), own)?;
    let shared = json!({ "select_file_dialogs": { "allowed": false } });
    set(&profile.join("Local State"), shared)
}

/// Changes some settings in one of the browser's files, and leaves the others.
fn set(file: &Path, settings: Value) -> io::Result<()> {
    let folder = file.parent().expect("it is in the profile");
    fs::create_dir_all(folder)?;
    let mut all = fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_else(|| json!({}));
    merge(&mut all, settings);
    fs::write(file, all.to_string())
}

fn merge(into: &mut Value, from: Value) {
    match from {
        Value::Object(from) if into.is_object() => {
            for (key, value) in from {
                merge(&mut into[key], value);
            }
        }
        from => *into = from,
    }
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;
    use crate::protocol::{Message, Reader, Writer};

    #[test]
    fn devtools_active_port_parses_port_and_websocket_path() {
        assert_eq!(
            parse_active_port("54321\n/devtools/browser/abc-123\n"),
            Some((54321, "/devtools/browser/abc-123".to_owned()))
        );
        assert_eq!(parse_active_port("0\n/devtools/browser/abc\n"), None);
        assert_eq!(parse_active_port("54321\nrelative/path\n"), None);
        assert_eq!(parse_active_port(""), None);
    }

    #[test]
    fn windows_discovery_prefers_path_then_vendor_install_roots() {
        let dir = tempfile::tempdir().unwrap();
        let path_dir = dir.path().join("bin");
        let program_files = dir.path().join("Program Files");
        fs::create_dir_all(&path_dir).unwrap();
        let edge_path = program_files.join(r"Microsoft\Edge\Application\msedge.exe");
        fs::create_dir_all(edge_path.parent().unwrap()).unwrap();
        fs::write(&edge_path, b"mz").unwrap();
        assert_eq!(
            find_installed_windows(
                std::slice::from_ref(&path_dir),
                std::slice::from_ref(&program_files),
            ),
            Some(edge_path)
        );

        let chrome_in_path = path_dir.join("chrome.exe");
        fs::write(&chrome_in_path, b"mz").unwrap();
        assert_eq!(
            find_installed_windows(&[path_dir], &[program_files]),
            Some(chrome_in_path)
        );
    }

    #[test]
    fn cdp_websocket_bridges_null_delimited_commands_and_replies() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let WsMessage::Text(command) = ws.read().unwrap() else {
                panic!("expected text command");
            };
            let parsed: Value = serde_json::from_str(&command).unwrap();
            assert_eq!(parsed["id"], 1);
            assert_eq!(parsed["method"], "Browser.getVersion");
            ws.send(WsMessage::Ping(vec![1, 2, 3].into())).unwrap();
            let reply = json!({ "id": 1, "result": { "product": "Chrome/135.0" } }).to_string();
            ws.send(WsMessage::Text(reply.into())).unwrap();
            loop {
                match ws.read() {
                    Ok(WsMessage::Pong(p)) => {
                        assert_eq!(&*p, &[1, 2, 3]);
                        break;
                    }
                    Ok(_) => {}
                    Err(err) => panic!("expected pong: {err}"),
                }
            }
            let _ = ws.close(None);
        });

        let client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let url = format!("ws://127.0.0.1:{port}/devtools/browser/test");
        let (commands, messages) = bridge_cdp_websocket(client, &url).unwrap();
        let writer = Writer::new(commands);
        let mut reader = Reader::new(messages);
        let id = writer.send(&None, "Browser.getVersion", json!({}), |_| {});
        assert_eq!(id, 1);

        match reader.next() {
            Some(Message::Reply {
                id: 1,
                result: Ok(val),
            }) => assert_eq!(val["product"], "Chrome/135.0"),
            _other => panic!("unexpected message"),
        }
        drop(writer);
        assert!(reader.next().is_none());
        server.join().unwrap();
    }
}
