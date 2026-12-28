//! A desktop with nothing on it but mia: a display, a window manager, a session bus and a home.

use std::{
    env,
    ffi::OsStr,
    fs::{self, DirEntry},
    io::{BufRead as _, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use tempfile::TempDir;

/// The mia to test: the one that was just built, unless another is named.
pub fn program() -> String {
    env::var("MIA_PROGRAM").unwrap_or_else(|_| env!("CARGO_BIN_EXE_mia").into())
}

/// Far more than anything here takes, even on a busy machine.
pub const PATIENCE: Duration = Duration::from_secs(300);

/// How long something that must not happen is given to happen.
const A_WHILE: Duration = Duration::from_secs(2);

/// How long the desktop has to show what comes of something.
pub const MOMENT: Duration = Duration::from_millis(500);

pub struct Desktop {
    root: TempDir,
    display: String,
    bus: String,
    /// What the user's session has set besides.
    variables: Vec<(String, String)>,
    session: Vec<Child>,
    /// The display and what is on it.
    screen: Vec<Child>,
}

impl Desktop {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for folder in ["home", "run"] {
            fs::create_dir(root.path().join(folder)).unwrap();
        }
        let (daemon, bus) = bus();
        let mut desktop = Self {
            root,
            display: String::new(),
            bus,
            variables: Vec::new(),
            session: vec![daemon],
            screen: Vec::new(),
        };
        desktop.begin_display();
        desktop
    }

    pub fn begin_display(&mut self) {
        let screen = ["-screen", "0", "1440x900x24", "-nolisten", "tcp"];
        let (screen, number) =
            announcing(Command::new("Xvfb").args(["-displayfd", "1"]).args(screen));
        self.display = format!(":{number}");
        // It says early that it is there, and then misses the windows that open while it starts.
        let ready = self.root.path().join(format!("ready-{number}"));
        let when_ready = format!("touch {}", ready.display());
        let mut manager = self.command("openbox");
        let manager = manager.args(["--sm-disable", "--startup", &when_ready]);
        self.screen = vec![screen, manager.spawn().unwrap()];
        self.wait_until("a window manager", |_| ready.exists());
    }

    /// The display goes, as with a crash of its server or a connection from afar that ends.
    pub fn end_display(&mut self) {
        self.screen.iter_mut().for_each(kill);
        self.screen.clear();
    }

    /// The user leaves the desktop.
    pub fn end_session(&mut self) {
        self.end_display();
        self.session.iter_mut().for_each(kill);
        self.session.clear();
    }

    /// Sets a variable that all programs of the session have from now on.
    pub fn set(&mut self, name: &str, value: &str) {
        self.variables.retain(|(it, _)| it != name);
        self.variables.push((name.into(), value.into()));
    }

    /// Starts an unlocked system keyring on this desktop's session bus.
    pub fn unlock_keyring(&mut self) {
        use std::io::Write as _;
        let mut keyring = self.command("gnome-keyring-daemon");
        let mut keyring = keyring
            .args(["--foreground", "--unlock", "--components=secrets"])
            .env("XDG_DATA_HOME", self.home().join(".local/share"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        keyring
            .stdin
            .take()
            .unwrap()
            .write_all(b"password")
            .unwrap();
        self.session.push(keyring);
        self.wait_until("the keyring", |desktop| {
            desktop
                .command("dbus-send")
                .args(["--session", "--print-reply", "--dest=org.freedesktop.DBus"])
                .args(["/", "org.freedesktop.DBus.GetNameOwner"])
                .arg("string:org.freedesktop.secrets")
                .output()
                .unwrap()
                .status
                .success()
        });
    }

    /// Runs mia in a terminal with no display and returns what it printed.
    pub fn run_headless(&self, arguments: &[&str]) -> Output {
        let mut command = self.command(program());
        command
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .args(arguments)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap()
    }

    pub fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }

    pub fn data(&self) -> PathBuf {
        self.home().join(".local/share/mia")
    }

    /// What is in here is gone when the user leaves.
    pub fn run(&self) -> PathBuf {
        self.root.path().join("run")
    }

    pub fn display(&self) -> &str {
        &self.display
    }

    /// The address of the session bus.
    pub fn bus(&self) -> &str {
        &self.bus
    }

    /// A folder in the user's home.
    pub fn folder(&self, name: &str) -> PathBuf {
        let folder = self.home().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("HOME", self.home())
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("LANG", "C.UTF-8")
            .env("DISPLAY", &self.display)
            .env("DBUS_SESSION_BUS_ADDRESS", &self.bus)
            .env("XDG_RUNTIME_DIR", self.run())
            .envs(self.variables.iter().cloned())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Starts mia as a launcher does it: with no terminal around it. If it takes a window, it
    /// becomes that.
    pub fn start(&self, arguments: &[&str]) -> Mia {
        self.start_this(Path::new(&program()), arguments)
    }

    /// The same with another program than the one that is under test.
    pub fn start_this(&self, mia: &Path, arguments: &[&str]) -> Mia {
        let mut mia = self.command(mia);
        // What it complains about shows when a test fails.
        mia.args(arguments).stderr(Stdio::inherit());
        Mia(mia.spawn().unwrap())
    }

    /// Starts mia and waits for its window.
    pub fn open(&self) -> (Mia, String) {
        let mia = self.start(&[]);
        (mia, self.sees_window())
    }

    /// What runs as mia's service. That is one at most, and for a moment one more, which ends as
    /// soon as it finds that it is not the first.
    fn services(&self) -> Vec<Service> {
        let run = format!("XDG_RUNTIME_DIR={}", text(&self.root.path().join("run")));
        let processes = fs::read_dir("/proc").unwrap().flatten();
        let services = processes.filter(|process| {
            let read = |file| fs::read(process.path().join(file)).unwrap_or_default();
            let (command, environment) = (read("cmdline"), read("environ"));
            let is_end = |byte: &u8| *byte == 0;
            command.split(is_end).any(|it| it == b"serve")
                && environment.split(is_end).any(|it| it == run.as_bytes())
        });
        let number = |process: DirEntry| process.file_name().into_string().unwrap();
        services.map(number).map(Service).collect()
    }

    pub fn has_service(&self) -> bool {
        !self.services().is_empty()
    }

    #[track_caller]
    pub fn sees_service(&self) -> Service {
        let mut services = Vec::new();
        self.wait_until("one service", |desktop| {
            services = desktop.services();
            services.len() == 1
        });
        services.remove(0)
    }

    fn asks(&self, program: &str, arguments: &[&str]) -> String {
        let mut asked = self.command(program);
        let Output { stdout, .. } = asked
            .args(arguments)
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        String::from_utf8(stdout).unwrap().trim().into()
    }

    /// The windows of mia that are on the screen.
    pub fn windows(&self) -> Vec<String> {
        let found = self.asks("xdotool", &["search", "--onlyvisible", "--class", "^mia$"]);
        found.lines().map(str::to_owned).collect()
    }

    #[track_caller]
    pub fn sees_window(&self) -> String {
        self.wait_until("a window", |desktop| !desktop.windows().is_empty());
        self.windows().remove(0)
    }

    #[track_caller]
    pub fn sees_no_window(&self) {
        self.wait_until("no window", |desktop| desktop.windows().is_empty());
    }

    pub fn is_in_front(&self, window: &str) -> bool {
        self.asks("xdotool", &["getactivewindow"]) == window
    }

    #[track_caller]
    pub fn bring_to_front(&self, window: &str) {
        self.wait_until("the window in front", |desktop| {
            desktop.asks("xdotool", &["windowactivate", window]);
            thread::sleep(Duration::from_millis(50));
            desktop.is_in_front(window)
        });
    }

    /// Opens the window of another program, which then is in front.
    pub fn open_another(&mut self) {
        let another = self.command("xev").args(["-name", "another"]).spawn();
        self.screen.push(another.unwrap());
        self.wait_until("another window", |desktop| {
            let active = desktop.asks("xdotool", &["getactivewindow", "getwindowname"]);
            active == "another"
        });
    }

    /// Closes a window as its button does, and waits until it is gone.
    #[track_caller]
    pub fn close(&self, window: &str) {
        let is_gone = |desktop: &Self| !desktop.windows().iter().any(|it| it == window);
        self.wait_until("the window to close", |desktop| {
            desktop.asks("xdotool", &["windowactivate", window]);
            thread::sleep(Duration::from_millis(100));
            if desktop.is_in_front(window) {
                desktop.keys(&["alt+F4"]);
            }
            (0..200).any(|_| {
                is_gone(desktop) || {
                    thread::sleep(Duration::from_millis(50));
                    false
                }
            })
        });
    }

    /// Quits mia although it says that something is at work.
    #[track_caller]
    pub fn quit(&self) {
        let mut asking = Vec::new();
        self.wait_until("mia to end", |desktop| {
            asking.push(desktop.start(&["quit"]));
            thread::sleep(MOMENT);
            // The question begins at the button that keeps mia running.
            if let [window, ..] = &desktop.windows()[..] {
                desktop.press(window, &["Tab", "Return"]);
            }
            !desktop.has_service()
        });
    }

    /// A window that is just coming to the front does not get all keys.
    fn press(&self, window: &str, keys: &[&str]) {
        self.asks("xdotool", &["windowactivate", window]);
        self.keys(keys);
    }

    /// Presses keys, one after the other, in whatever is in front.
    pub fn keys(&self, keys: &[&str]) {
        for key in keys {
            self.asks("xdotool", &["key", key]);
            thread::sleep(MOMENT);
        }
    }

    /// Types this in whatever is in front.
    pub fn types(&self, text: &str) {
        self.asks("xdotool", &["type", "--delay", "40", text]);
        thread::sleep(MOMENT);
    }

    #[track_caller]
    pub fn wait_until(&self, what: &str, mut is_so: impl FnMut(&Self) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !is_so(self) {
            if Instant::now() > end {
                let picture = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{what}.png"));
                self.asks("import", &["-window", "root", text(&picture)]);
                panic!("gave up waiting for {what}, see {}", picture.display());
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.end_session();
        // A window that has not noticed yet may start one more.
        while let Some(service) = self.services().pop() {
            service.signal("KILL");
            thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Starts a bus and returns its address.
pub fn bus() -> (Child, String) {
    let bus = ["--session", "--nofork", "--print-address=1"];
    announcing(Command::new("dbus-daemon").args(bus))
}

/// Starts a program and waits for the first line it says.
fn announcing(command: &mut Command) -> (Child, String) {
    let command = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().unwrap();
    let mut line = String::new();
    let said = child.stdout.take().unwrap();
    BufReader::new(said).read_line(&mut line).unwrap();
    (child, line.trim().into())
}

pub fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// A mia that was started. It is gone at the latest when the test is over.
pub struct Mia(Child);

impl Mia {
    #[track_caller]
    pub fn ends(&mut self) -> ExitStatus {
        let end = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < end, "mia does not end");
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn is_running(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }

    pub fn has_ended_soon(&mut self) -> bool {
        thread::sleep(A_WHILE);
        !self.is_running()
    }

    #[track_caller]
    pub fn goes_on(&mut self) {
        assert!(!self.has_ended_soon(), "mia has ended");
    }

    /// `name` is that of a signal, such as `TERM`.
    pub fn signal(&self, name: &str) {
        signal(&self.0.id().to_string(), name);
    }
}

impl Drop for Mia {
    fn drop(&mut self) {
        kill(&mut self.0);
    }
}

/// The service of mia, by its process. Nobody here has started it.
#[derive(Debug, PartialEq, Eq)]
pub struct Service(String);

impl Service {
    pub fn process(&self) -> PathBuf {
        Path::new("/proc").join(&self.0)
    }

    pub fn is_running(&self) -> bool {
        self.process().exists()
    }

    #[track_caller]
    pub fn ends(&self) {
        let end = Instant::now() + PATIENCE;
        while self.is_running() {
            assert!(Instant::now() < end, "the service does not end");
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[track_caller]
    pub fn goes_on(&self) {
        thread::sleep(A_WHILE);
        assert!(self.is_running(), "the service has ended");
    }

    /// `name` is that of a signal, such as `TERM`.
    pub fn signal(&self, name: &str) {
        signal(&self.0, name);
    }
}

fn signal(process: &str, name: &str) {
    // It may have ended by itself.
    let _ = Command::new("kill").args(["-s", name, process]).status();
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}
