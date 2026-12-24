//! Finding a browser on this machine and starting it.

use std::{
    env,
    fs::{self, File},
    io::{self, PipeReader, PipeWriter},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use command_fds::{CommandFdExt as _, FdMapping};
use rustix::process::{Pid, Resource, Rlimit, prlimit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

/// A program that has been started, with the two ends of its DevTools protocol.
pub struct Started {
    pub child: Child,
    pub commands: PipeWriter,
    pub messages: PipeReader,
}

impl Program {
    /// The first installed browser.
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

    pub(crate) fn not_found() -> NoBrowser {
        NoBrowser::NotFound {
            looked_for: NAMES.map(Into::into).into(),
        }
    }

    /// Starts the program on a display, with everything it keeps in `folder`.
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
}

/// Deletes reports of crashes, which hold parts of the memory.
pub fn forget_crashes(folder: &Path) {
    // There may be none.
    let _ = fs::remove_dir_all(crashes(folder));
}

fn crashes(folder: &Path) -> PathBuf {
    folder.join("crashes")
}

/// Why the program that was just started in `folder` has ended.
pub fn failure(folder: &Path) -> NoBrowser {
    let said = fs::read(log(folder)).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    let first = said.lines().take(5).collect::<Vec<_>>();
    let said = first.join("\n");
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
