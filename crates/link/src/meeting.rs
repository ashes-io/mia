//! How a window or another program finds the service, and how the two make sure of each other.

#[cfg(unix)]
use std::os::unix::{fs::MetadataExt as _, net::UnixStream};
#[cfg(windows)]
use std::{
    env,
    io::Write as _,
    net::{SocketAddr, TcpStream},
    time::{Duration, UNIX_EPOCH},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use mia_domain::Refused;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tungstenite::protocol::Role;

#[cfg(windows)]
use crate::carrier::LocalTcp;
#[cfg(unix)]
use crate::carrier::of_this_user;
use crate::{
    Reply,
    carrier::Carrier,
    frames::{self, Frame, Frames, Voice},
    questions::Question,
    service::Service,
};

/// Which mia this is. On one machine there is no promise between two that are not the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Build(String);

impl Build {
    /// Two files are two builds, even if they have the same version.
    #[cfg(unix)]
    pub fn of_this_program() -> io::Result<Self> {
        // This is the right one even after an update has put another in its place.
        let file = fs::metadata("/proc/self/exe")?;
        let version = env!("CARGO_PKG_VERSION");
        let (size, seconds, nanoseconds) = (file.size(), file.mtime(), file.mtime_nsec());
        Ok(Self(format!("{version} {size} {seconds}.{nanoseconds:09}")))
    }

    #[cfg(windows)]
    pub fn of_this_program() -> io::Result<Self> {
        let file = env::current_exe().and_then(fs::metadata)?;
        let version = env!("CARGO_PKG_VERSION");
        let size = file.len();
        let (seconds, nanoseconds) = file
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map_or((0, 0), |age| (age.as_secs(), age.subsec_nanos()));
        Ok(Self(format!("{version} {size} {seconds}.{nanoseconds:09}")))
    }

    pub fn version(&self) -> &str {
        self.0.split_whitespace().next().unwrap_or(&self.0)
    }
}

impl From<String> for Build {
    fn from(name: String) -> Self {
        Self(name)
    }
}

/// When the service is to end. A service of any build understands that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    /// As soon as nobody is at work.
    WhenIdle,
    Now,
}

/// What both ends say first.
#[derive(Serialize, Deserialize)]
struct Hello {
    mia: Build,
}

/// What the caller says then.
#[derive(Serialize, Deserialize)]
pub enum Purpose {
    /// It is a window from now on.
    Window,
    /// It follows what goes on and does what the user wants, as a window does, but is none:
    /// nobody can ask anything of it.
    Control,
    /// It has one question, which follows.
    Word,
    /// It shows this page, and may offer memory for its pictures.
    #[cfg(feature = "browser")]
    Page(
        mia_browser::PageId,
        mia_browser::Size,
        Option<crate::pages::SharedMemory>,
    ),
    /// It wants nothing else.
    End(End),
}

pub fn socket(run: &Path) -> PathBuf {
    run.join("window.sock")
}

/// Who answers.
pub enum Called {
    Service(Caller),
    Nobody,
    /// A service of another build. It has the data, and all it understands is [`end`].
    Other(Build),
}

/// Somebody who has reached the service and has not said what for.
pub struct Caller {
    pub(crate) run: Option<PathBuf>,
    pub(crate) build: Build,
    /// Pictures of pages may take the way through shared memory.
    pub(crate) may_share: bool,
    voice: Arc<Voice>,
    frames: Frames,
}

/// Calls the service that listens in the folder `run`.
pub fn call(run: &Path, build: &Build) -> io::Result<Called> {
    let Some(carrier) = connect_here(run)? else {
        return Ok(Called::Nobody);
    };
    match call_over(carrier, build)? {
        Called::Service(mut caller) => {
            caller.run = Some(run.to_owned());
            Ok(Called::Service(caller))
        }
        other => Ok(other),
    }
}

/// Calls the service at the other end of `carrier`.
pub fn call_over(carrier: Arc<dyn Carrier>, build: &Build) -> io::Result<Called> {
    let Some((service, voice, frames)) = meet(carrier, build)? else {
        return Ok(Called::Nobody);
    };
    if service != *build {
        return Ok(Called::Other(service));
    }
    Ok(Called::Service(Caller {
        run: None,
        build: service,
        may_share: voice.may_share(),
        voice,
        frames,
    }))
}

/// Has the service end, whatever its build is. This returns once the service has been told, and
/// nobody has to be there.
pub fn end(run: &Path, when: End) -> io::Result<()> {
    let build = Build::of_this_program()?;
    let Some(carrier) = connect_here(run)? else {
        return Ok(());
    };
    let Some((_, voice, mut frames)) = meet(carrier, &build)? else {
        return Ok(());
    };
    say(&voice, &Purpose::End(when))?;
    // It hangs up when it has read that.
    match frames.next() {
        Err(error) if error.kind() == io::ErrorKind::TimedOut => Err(error),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn connect_here(run: &Path) -> io::Result<Option<Arc<dyn Carrier>>> {
    use io::ErrorKind::{ConnectionRefused, NotFound};
    match UnixStream::connect(socket(run)) {
        Ok(stream) => of_this_user(stream).map(Some),
        Err(error) if matches!(error.kind(), ConnectionRefused | NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(windows)]
fn connect_here(run: &Path) -> io::Result<Option<Arc<dyn Carrier>>> {
    use io::ErrorKind::{
        AddrNotAvailable, BrokenPipe, ConnectionRefused, ConnectionReset, NotFound, TimedOut,
    };
    let text = match fs::read_to_string(socket(run)) {
        Ok(text) => text,
        Err(error) if error.kind() == NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let Some((port, cookie)) = parse_local_socket(&text) else {
        return Ok(None);
    };
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = match TcpStream::connect_timeout(&address, Duration::from_millis(200)) {
        Ok(stream) => stream,
        Err(error)
            if matches!(
                error.kind(),
                ConnectionRefused | TimedOut | AddrNotAvailable
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let _ = stream.set_nodelay(true);
    stream.set_write_timeout(Some(frames::MEETING))?;
    if let Err(error) = stream.write_all(&cookie) {
        return match error.kind() {
            BrokenPipe | ConnectionReset | TimedOut => Ok(None),
            _ => Err(error),
        };
    }
    Ok(Some(Arc::new(LocalTcp(stream))))
}

#[cfg(any(windows, test))]
pub(crate) fn parse_local_socket(text: &str) -> Option<(u16, [u8; 32])> {
    let mut parts = text.split_whitespace();
    let port: u16 = parts.next()?.parse().ok()?;
    let hex = parts.next()?;
    if port == 0 || hex.len() != 64 || parts.next().is_some() {
        return None;
    }
    let mut cookie = [0_u8; 32];
    for (i, slot) in cookie.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some((port, cookie))
}

/// Says hello to whoever is at the other end.
fn meet(
    carrier: Arc<dyn Carrier>,
    build: &Build,
) -> io::Result<Option<(Build, Arc<Voice>, Frames)>> {
    use io::ErrorKind::{BrokenPipe, ConnectionRefused, ConnectionReset, NotFound, UnexpectedEof};
    match greet(carrier, Role::Client, build) {
        Ok(greeted) => Ok(Some(greeted)),
        // Whoever hangs up without a word is about to end.
        Err(error) => match error.kind() {
            BrokenPipe | ConnectionRefused | ConnectionReset | NotFound | UnexpectedEof => Ok(None),
            _ => Err(error),
        },
    }
}

/// What both ends do first. Returns which build the other end is.
pub fn greet(
    carrier: Arc<dyn Carrier>,
    role: Role,
    build: &Build,
) -> io::Result<(Build, Arc<Voice>, Frames)> {
    let (voice, mut frames) = frames::open(carrier, role)?;
    say(&voice, &Hello { mia: build.clone() })?;
    let Hello { mia } = hear(&mut frames)?;
    Ok((mia, voice, frames))
}

/// Hears one thing of the meeting.
pub fn hear<T: DeserializeOwned>(frames: &mut Frames) -> io::Result<T> {
    let (_, said) = frames.next()?;
    Ok(serde_json::from_slice(&said)?)
}

/// Says one thing of the meeting.
fn say(voice: &Voice, said: &impl Serialize) -> io::Result<()> {
    voice.try_send(&Frame::new(0, said)?)
}

/// A caller that has already met and proved itself on another computer.
pub(crate) fn caller_from_parts(build: Build, voice: Arc<Voice>, frames: Frames) -> Caller {
    Caller {
        run: None,
        build,
        may_share: voice.may_share(),
        voice,
        frames,
    }
}

impl Caller {
    /// From now on this end does without what works only on the same machine, as if it were on
    /// another one.
    pub fn as_from_afar(mut self) -> Self {
        self.may_share = false;
        self
    }

    /// Says one thing and waits for the reply. This does not count as a window.
    pub fn ask(self, word: Value) -> Result<Value, Refused> {
        let begun = self.begin(&Purpose::Word);
        let (voice, mut frames) = begun.map_err(|_| Refused::OutOfReach)?;
        let question = Frame::new(1, &Question::Word(word)).expect("a word is plain data");
        let asked = voice.try_send(&question);
        asked.map_err(|_| Refused::OutOfReach)?;
        let (_, said) = frames.next().map_err(|_| Refused::Unknown)?;
        serde_json::from_slice(&said).unwrap_or(Err(Refused::Unknown))
    }

    /// From now on this is a window.
    ///
    /// If the service goes away without a goodbye, `revive` is called to start one unless one
    /// runs, and the window goes on with that. `hear` gets what the service says by itself. Both
    /// are called on a thread that everything else from the service waits for.
    pub fn open_window(
        self,
        revive: impl Fn() -> io::Result<()> + Send + 'static,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Service> {
        Service::open(self, revive, hear)
    }

    /// Says what this is for, which goes on with frames in both directions.
    pub(crate) fn begin(self, purpose: &Purpose) -> io::Result<(Arc<Voice>, Frames)> {
        let Self {
            voice, mut frames, ..
        } = self;
        say(&voice, purpose)?;
        frames.settle()?;
        Ok((voice, frames))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::hex_encode;

    #[test]
    fn local_socket_record_round_trips_port_and_cookie() {
        let cookie = [0x5a_u8; 32];
        let text = format!("49152 {}\n", hex_encode(&cookie));
        assert_eq!(parse_local_socket(&text), Some((49152, cookie)));
        assert_eq!(parse_local_socket("0 ".to_owned().as_str()), None);
        assert_eq!(parse_local_socket("49152 short"), None);
    }
}
