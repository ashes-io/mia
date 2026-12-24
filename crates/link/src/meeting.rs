//! How a window or another program finds the service, and how the two make sure of each other.

use std::{
    env, fs,
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    os::unix::{fs::MetadataExt as _, net::UnixStream},
    path::{Path, PathBuf},
    time::Duration,
};

use mia_browser::{PageId, Size};
use mia_domain::Refused;
use rustix::{
    net::sockopt::socket_peercred,
    process::{Uid, geteuid},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    Reply,
    frames::{Frame, Frames},
    questions::Question,
    service::Service,
};

/// Which mia this is. There is no promise between two that are not the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Build(String);

impl Build {
    /// Two files are two builds, even if they have the same version.
    pub fn of_this_program() -> io::Result<Self> {
        // This is the right one even after an update has put another in its place.
        let file = fs::metadata("/proc/self/exe")?;
        let version = env!("CARGO_PKG_VERSION");
        let (size, seconds, nanoseconds) = (file.size(), file.mtime(), file.mtime_nsec());
        Ok(Self(format!("{version} {size} {seconds}.{nanoseconds:09}")))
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

/// The first line of both ends.
#[derive(Serialize, Deserialize)]
struct Hello {
    mia: Build,
}

/// The second line of the caller.
#[derive(Serialize, Deserialize)]
pub enum Purpose {
    /// It is a window from now on. Frames follow.
    Window,
    /// It has one question, which follows in a frame.
    Word,
    /// It shows this page.
    Page(PageId, Size),
    /// It wants nothing else.
    End(End),
}

/// How long the other end may take for its part in the meeting.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// The longest line that is read.
const LINE: u64 = 1 << 10;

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
    pub(crate) run: PathBuf,
    pub(crate) build: Build,
    reader: BufReader<UnixStream>,
}

/// Calls the service that listens in the folder `run`.
pub fn call(run: &Path, build: &Build) -> io::Result<Called> {
    let Some((service, reader)) = reach(run, build)? else {
        return Ok(Called::Nobody);
    };
    if service != *build {
        return Ok(Called::Other(service));
    }
    Ok(Called::Service(Caller {
        run: run.to_owned(),
        build: service,
        reader,
    }))
}

/// Has the service end, whatever its build is. This returns once the service has been told, and
/// nobody has to be there.
pub fn end(run: &Path, when: End) -> io::Result<()> {
    let build = Build::of_this_program()?;
    let Some((_, mut reader)) = reach(run, &build)? else {
        return Ok(());
    };
    write_line(reader.get_ref(), &Purpose::End(when))?;
    // It hangs up when it has read that.
    reader.read_to_end(&mut Vec::new()).map(drop)
}

/// Says hello to whoever listens there.
fn reach(run: &Path, build: &Build) -> io::Result<Option<(Build, BufReader<UnixStream>)>> {
    use io::ErrorKind::{BrokenPipe, ConnectionRefused, ConnectionReset, NotFound, UnexpectedEof};
    let greeted = UnixStream::connect(socket(run)).and_then(|stream| greet(stream, build));
    match greeted {
        Ok(greeted) => Ok(Some(greeted)),
        // Whoever hangs up without a word is about to end.
        Err(error) => match error.kind() {
            BrokenPipe | ConnectionRefused | ConnectionReset | NotFound | UnexpectedEof => Ok(None),
            _ => Err(error),
        },
    }
}

/// What both ends do first. Returns which build the other end is.
pub fn greet(stream: UnixStream, build: &Build) -> io::Result<(Build, BufReader<UnixStream>)> {
    if !is_from(&stream, geteuid())? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    write_line(&stream, &Hello { mia: build.clone() })?;
    let mut reader = BufReader::new(stream);
    let Hello { mia } = read_line(&mut reader)?;
    Ok((mia, reader))
}

/// Whether a process of this user is at the other end.
fn is_from(stream: &UnixStream, user: Uid) -> io::Result<bool> {
    Ok(socket_peercred(stream)?.uid == user)
}

pub fn read_line<T: DeserializeOwned>(reader: &mut BufReader<UnixStream>) -> io::Result<T> {
    let mut line = String::new();
    if reader.by_ref().take(LINE).read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(serde_json::from_str(&line)?)
}

fn write_line(mut stream: &UnixStream, said: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(said)?;
    line.push(b'\n');
    stream.write_all(&line)
}

impl Caller {
    /// Says one thing and waits for the reply. This does not count as a window.
    pub fn ask(self, word: Value) -> Result<Value, Refused> {
        let stream = self.reader.get_ref();
        let frame = Frame::new(1, &Question::Word(word)).expect("a word is plain data");
        let asked = write_line(stream, &Purpose::Word)
            .and_then(|()| stream.set_read_timeout(None))
            .and_then(|()| frame.send(stream));
        asked.map_err(|_| Refused::OutOfReach)?;
        let said = Frames::new(self.reader).next();
        let (_, said) = said.map_err(|_| Refused::Unknown)?;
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
    pub(crate) fn begin(self, purpose: &Purpose) -> io::Result<(UnixStream, Frames)> {
        let stream = self.reader.get_ref().try_clone()?;
        write_line(&stream, purpose)?;
        stream.set_read_timeout(None)?;
        Ok((stream, Frames::new(self.reader)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_foreign_user_is_told_from_the_own_one() {
        let (stream, _other) = UnixStream::pair().unwrap();
        assert!(is_from(&stream, geteuid()).unwrap());
        let foreign = Uid::from_raw(geteuid().as_raw() + 1);
        assert!(!is_from(&stream, foreign).unwrap());
    }
}
