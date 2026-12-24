//! The one mia of a user. Whoever starts mia again reaches the one that runs.

use std::{
    ffi::OsString,
    fs::{self, File, TryLockError},
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use gpui_kit::GraphicalEnvironment;
use serde::{Deserialize, Serialize};

use crate::complaint::Complaint;

/// How long mia may take to do what someone wants. It may have a window to open.
const LIMIT: Duration = Duration::from_secs(20);

/// How long to try to reach a mia that runs but does not answer. One that quits gets the time to
/// end its agents.
const PATIENCE: Duration = Duration::from_secs(40);

/// What someone wants who starts mia.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Call {
    pub wish: Wish,
    pub desktop: Desktop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    /// To see mia's window, with this folder as a project.
    Show { folder: Option<PathBuf> },
    /// To have it end.
    Quit,
}

/// Where someone is who wants something of mia, and what lets a window come to the front there.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Desktop {
    /// With the token for Wayland.
    #[serde(with = "Environment")]
    pub environment: GraphicalEnvironment,
    /// The token for X11.
    pub startup_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "GraphicalEnvironment")]
struct Environment {
    wayland_display: Option<OsString>,
    x11_display: Option<OsString>,
    xdg_runtime_dir: Option<OsString>,
    current_desktop: Option<OsString>,
    activation_token: Option<String>,
}

/// The variables in which a launcher passes on what lets a window come to the front. They are
/// meant for one start and no program that this one starts.
pub const TOKENS: [&str; 2] = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"];

impl Desktop {
    /// The one that this program was started on.
    pub fn here() -> Self {
        let [activation_token, startup_id] = TOKENS.map(|name| std::env::var(name).ok());
        Self {
            environment: GraphicalEnvironment {
                activation_token,
                ..GraphicalEnvironment::detect()
            },
            startup_id,
        }
    }

    /// Fails if there is none.
    pub fn check(&self) -> Result<(), Complaint> {
        let GraphicalEnvironment {
            wayland_display,
            x11_display,
            ..
        } = &self.environment;
        match (wayland_display, x11_display) {
            (None, None) => Err(Complaint::NoDesktop),
            _ => Ok(()),
        }
    }
}

/// Whether the mia that runs could do what was wanted, or why not.
type Answer = Result<(), String>;

/// A call that waits for an answer. Whoever made it tries again if it is dropped instead.
pub struct Visit {
    pub call: Call,
    caller: UnixStream,
}

impl Visit {
    pub fn answer(mut self, answer: Answer) {
        let answer = serde_json::to_vec(&answer).expect("an answer is plain data");
        // They may have lost patience.
        let _ = self.caller.write_all(&answer);
    }
}

/// Who has it is the one mia, until it is dropped or the program ends, however it does.
pub struct Instance {
    _lock: File,
}

impl Instance {
    /// Becomes the one mia, and has `hear` called for everyone who starts it again. `None` if
    /// there is one already, which has done what the call wants.
    ///
    /// `run` is a folder that belongs to the user alone.
    pub fn claim(
        run: &Path,
        call: &Call,
        hear: impl Fn(Visit) + Send + 'static,
    ) -> io::Result<Option<Self>> {
        let lock = File::create(run.join("mia.lock"))?;
        let end = Instant::now() + PATIENCE;
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::Error(error)) => return Err(error),
                Err(TryLockError::WouldBlock) => {}
            }
            // The other one may be about to listen, or about to end.
            if let Some(answer) = pass_on(run, call) {
                return answer.map(|()| None).map_err(io::Error::other);
            }
            if Instant::now() > end {
                let words = "mia is running, but does not answer";
                return Err(io::Error::new(io::ErrorKind::TimedOut, words));
            }
            thread::sleep(Duration::from_millis(50));
        }
        // Nobody else has the lock, so this is left from a mia that was killed.
        let socket = socket(run);
        if let Err(error) = fs::remove_file(&socket)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        let listener = UnixListener::bind(&socket)?;
        thread::Builder::new()
            .name("instance".into())
            .spawn(move || {
                for caller in listener.incoming().flatten() {
                    if let Some(visit) = receive(caller) {
                        hear(visit);
                    }
                }
            })?;
        Ok(Some(Self { _lock: lock }))
    }
}

/// Has the mia that runs do what the call wants. `None` if there is none, or it does not answer.
pub fn pass_on(run: &Path, call: &Call) -> Option<Answer> {
    let answer = || -> io::Result<Answer> {
        let mut mia = UnixStream::connect(socket(run))?;
        mia.set_read_timeout(Some(LIMIT))?;
        mia.set_write_timeout(Some(LIMIT))?;
        let mut line = serde_json::to_vec(call)?;
        line.push(b'\n');
        mia.write_all(&line)?;
        Ok(serde_json::from_reader(&mia)?)
    };
    answer().ok()
}

fn receive(caller: UnixStream) -> Option<Visit> {
    /// More than any call has.
    const LENGTH: u64 = 1 << 20;
    // Who connects and says nothing keeps others waiting.
    caller.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut line = String::new();
    BufReader::new(&caller)
        .take(LENGTH)
        .read_line(&mut line)
        .ok()?;
    let call = serde_json::from_str(&line).ok()?;
    Some(Visit { call, caller })
}

fn socket(run: &Path) -> PathBuf {
    run.join("window.sock")
}
