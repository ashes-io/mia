//! The same program on a Wayland desktop, which decides by itself who comes to the front.

use std::{
    fs::{self, Permissions},
    os::unix::fs::PermissionsExt as _,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use tempfile::TempDir;

use crate::desktop::PATIENCE;

/// Draws into memory, and lets only a program with a token come to the front.
const CONFIGURATION: &str = "
    output HEADLESS-1 resolution 1440x900
    focus_on_window_activation focus
    xwayland disable
";

struct Sway {
    root: TempDir,
    program: Child,
}

impl Sway {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        // It turns down a folder that others can look into.
        fs::set_permissions(root.path(), Permissions::from_mode(0o700)).unwrap();
        let configuration = root.path().join("sway");
        fs::write(&configuration, CONFIGURATION).unwrap();
        let program = Command::new("dbus-run-session")
            .args(["sway", "--config"])
            .arg(&configuration)
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("LANG", "C.UTF-8")
            .env("HOME", root.path())
            .env("XDG_RUNTIME_DIR", root.path())
            .env("WLR_BACKENDS", "headless")
            .env("WLR_RENDERER", "pixman")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let sway = Self { root, program };
        sway.wait_until("the desktop", |sway| sway.socket().is_some());
        sway
    }

    fn socket(&self) -> Option<PathBuf> {
        let files = fs::read_dir(self.root.path()).unwrap().flatten();
        let mut paths = files.map(|file| file.path());
        paths.find(|path| path.extension().is_some_and(|it| it == "sock"))
    }

    fn tell(&self, words: &[&str]) -> Vec<u8> {
        let mut told = Command::new("swaymsg");
        told.arg("--socket").arg(self.socket().unwrap()).args(words);
        told.output().unwrap().stdout
    }

    /// Has the desktop start mia, as when its icon is pressed.
    fn start(&self) {
        self.tell(&["exec", env!("CARGO_BIN_EXE_mia")]);
    }

    /// Whether mia has a window, and that is in front. `None` if it has none.
    fn is_in_front(&self) -> Option<bool> {
        fn find(node: &Value) -> Option<&Value> {
            let below = node["nodes"].as_array()?;
            let is_mia = node["app_id"] == "mia";
            is_mia
                .then_some(node)
                .or_else(|| below.iter().find_map(find))
        }
        let tree = self.tell(&["--type", "get_tree"]);
        let tree = serde_json::from_slice(&tree).unwrap();
        find(&tree)?["focused"].as_bool()
    }

    #[track_caller]
    fn wait_until(&self, what: &str, is_so: impl Fn(&Self) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !is_so(self) {
            assert!(Instant::now() < end, "gave up waiting for {what}");
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Sway {
    fn drop(&mut self) {
        self.tell(&["exit"]);
        let _ = self.program.wait();
    }
}

#[test]
fn on_wayland_mia_comes_to_the_front_too_when_it_is_started_again() {
    let desktop = Sway::new();
    desktop.start();
    desktop.wait_until("the window", |it| it.is_in_front() == Some(true));
    // To an empty part of the desktop.
    desktop.tell(&["workspace", "elsewhere"]);
    desktop.wait_until("mia to be behind", |it| it.is_in_front() == Some(false));

    desktop.start();
    desktop.wait_until("mia in front", |it| it.is_in_front() == Some(true));

    desktop.tell(&["[app_id=mia]", "kill"]);
    desktop.wait_until("the window to close", |it| it.is_in_front().is_none());
}
