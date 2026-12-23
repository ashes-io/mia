//! Tests that need an environment of their own: they run in a process of their own.

use std::{
    env,
    io::{BufRead as _, BufReader, Write as _},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

/// A desktop session of its own, with a message bus and a keyring.
pub struct Desktop {
    pub folder: tempfile::TempDir,
    programs: Vec<Child>,
    pub bus: String,
}

impl Desktop {
    pub fn start() -> Self {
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
    pub fn locked() -> Self {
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

    /// Runs the ignored test with this name of this very program here, and returns what it printed.
    pub fn run(&self, test: &str) -> String {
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

/// Runs the ignored test with this name in a process of its own, where the environment can be
/// whatever the test needs, and returns what it printed.
pub fn run_in(command: &mut Command, test: &str) -> String {
    let output = command
        .args([test, "--exact", "--ignored", "--nocapture"])
        .output()
        .expect("the test program runs");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{test}: {text}{errors}");
    assert!(text.contains("1 passed"), "there is no test {test}: {text}");
    text + &errors
}

/// This very program, to run one of its tests with [`run_in`].
pub fn this_program() -> Command {
    Command::new(env::current_exe().unwrap())
}
