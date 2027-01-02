//! Pages of the browser in front of windows. Each page that a window shows has a connection of its
//! own, so that its large pictures hold nothing else up.
//!
//! A picture goes over behind what is said about it. On one machine there is a shorter way: the
//! window has made two pieces of memory and offers them when it opens the page. The service writes
//! a picture into one of them and says that it is there, and the window copies it.
//!
//! Either way the window says when it has a picture, and there are never more than two under way.
//! A service that waits leaves out what is no longer to be seen.

#[cfg(feature = "service")]
pub mod easel;

use std::{
    fs::{self, File},
    io, mem,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};
#[cfg(unix)]
use std::{
    os::{fd::AsRawFd as _, unix::fs::FileExt as _},
    process,
};

use cursor_icon::CursorIcon;
use mia_browser::{Go, Input, PageId, Picture, Point, Popup, Rect, Screen, Size};
use mia_domain::any_path;
use mia_news::{Feed, Follower};
#[cfg(unix)]
use rustix::fs::{MemfdFlags, memfd_create};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use uuid::Uuid;

use crate::{
    Caller,
    frames::{Frame, Frames, Voice},
    meeting::Purpose,
};

/// What a window says to a page.
#[derive(Serialize, Deserialize)]
pub enum Said {
    Resize(Size),
    Input(Input),
    Offer(String),
    Go(Go),
    TakeControl,
    Answer {
        accept: bool,
        text: Option<String>,
    },
    GiveFiles(#[serde(with = "any_path::list")] Vec<PathBuf>),
    UploadFiles(Vec<(String, Vec<u8>)>),
    /// It has a screen, and the memory in which that was is free.
    Copied,
}

/// What the service says of a [`Screen`].
#[derive(Serialize, Deserialize)]
pub struct Shown {
    /// The pictures are in memory, and do not follow.
    is_shared: bool,
    picture: Main,
    popups: Vec<(Point, Place)>,
    cursor: String,
    caret: Option<Rect>,
}

/// The picture of the page itself.
#[derive(Serialize, Deserialize)]
pub enum Main {
    None,
    /// The one of the last screen.
    Same,
    New(Place),
}

/// Where a picture is among all those of a screen.
#[derive(Serialize, Deserialize)]
pub struct Place {
    at: u64,
    length: u64,
    width: u32,
    height: u32,
    compressed: bool,
}

/// How many screens may be under way. Each has a piece of memory, and they are used in turns.
const PIECES: usize = 2;

/// Where the service finds the memory of a window, if it is on the same machine.
#[derive(Serialize, Deserialize)]
pub struct SharedMemory {
    pieces: [String; PIECES],
    /// Stands at the beginning of each. If it does, they are the ones that are meant.
    sign: uuid::Uuid,
}

/// Where the first picture begins, behind the sign.
#[cfg(unix)]
const START: u64 = size_of::<Uuid>() as u64;

impl SharedMemory {
    #[cfg(unix)]
    fn make() -> io::Result<(Self, [File; PIECES])> {
        let sign = Uuid::new_v4();
        let piece = || {
            let piece = File::from(memfd_create("mia page", MemfdFlags::CLOEXEC)?);
            piece.write_all_at(sign.as_bytes(), 0)?;
            io::Result::Ok(piece)
        };
        let made = [piece()?, piece()?];
        // Memory has no name of its own, but every process of this user can open what another
        // one has open.
        let name = |piece: &File| format!("/proc/{}/fd/{}", process::id(), piece.as_raw_fd());
        let pieces = made.each_ref().map(name);
        Ok((Self { pieces, sign }, made))
    }

    #[cfg(windows)]
    fn make() -> io::Result<(Self, [File; PIECES])> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// One page in front of the user. It draws while this lives and its screens are followed.
///
/// Its methods do what those of [`mia_browser::View`] do.
pub struct PageView {
    way: Arc<Mutex<Way>>,
    may_share: bool,
}

/// The way to the page.
enum Way {
    /// It is not found yet. This has been said meanwhile.
    Sought(Vec<Frame>),
    Found(Arc<Voice>),
    Gone,
}

impl PageView {
    /// `call` reaches the service.
    pub(crate) fn open(
        page: PageId,
        size: Size,
        may_share: bool,
        call: impl FnOnce() -> io::Result<Caller> + Send + 'static,
    ) -> (Self, Follower<Screen>) {
        let (feed, follower) = Feed::new();
        let way = Arc::new(Mutex::new(Way::Sought(Vec::new())));
        let view = Self {
            way: way.clone(),
            may_share,
        };
        // Without the thread there is no page, and the follower is told so.
        let _ = thread::Builder::new().name("page".into()).spawn(move || {
            // It ends with the page or with the view, and nobody has to know which.
            let _ = call().and_then(|caller| {
                // Without memory the pictures take the longer way.
                let shared = caller.may_share.then(SharedMemory::make);
                let (shared, memory) = shared.and_then(Result::ok).unzip();
                let (voice, frames) = caller.begin(&Purpose::Page(page, size, shared))?;
                match begin(&way, voice) {
                    true => follow(&way, &feed, frames, memory.as_ref()),
                    false => Ok(()),
                }
            });
            leave(&way);
        });
        (view, follower)
    }

    pub fn resize(&self, size: Size) {
        say(&self.way, &Said::Resize(size));
    }

    pub fn input(&self, input: Input) {
        say(&self.way, &Said::Input(input));
    }

    pub fn offer(&self, text: String) {
        say(&self.way, &Said::Offer(text));
    }

    pub fn go(&self, to: Go) {
        say(&self.way, &Said::Go(to));
    }

    pub fn take_control(&self) {
        say(&self.way, &Said::TakeControl);
    }

    pub fn answer(&self, accept: bool, text: Option<String>) {
        say(&self.way, &Said::Answer { accept, text });
    }

    pub fn give_files(&self, files: Vec<PathBuf>) {
        if self.may_share || files.is_empty() {
            return say(&self.way, &Said::GiveFiles(files));
        }
        let mut uploaded = Vec::with_capacity(files.len());
        for path in files {
            if let Ok(bytes) = fs::read(&path) {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "file".into());
                uploaded.push((name, bytes));
            }
        }
        say(&self.way, &Said::UploadFiles(uploaded));
    }
}

impl Drop for PageView {
    fn drop(&mut self) {
        leave(&self.way);
    }
}

/// Says what has waited until now. False if the view is gone already.
fn begin(way: &Mutex<Way>, voice: Arc<Voice>) -> bool {
    let mut way = lock(way);
    let Way::Sought(waiting) = &*way else {
        voice.hang_up();
        return false;
    };
    waiting.iter().for_each(|frame| voice.send(frame));
    *way = Way::Found(voice);
    true
}

fn say(way: &Mutex<Way>, said: &Said) {
    let frame = Frame::new(0, said).expect("this is plain data");
    match &mut *lock(way) {
        Way::Sought(waiting) => waiting.push(frame),
        Way::Found(voice) => voice.send(&frame),
        Way::Gone => {}
    }
}

fn leave(way: &Mutex<Way>) {
    if let Way::Found(voice) = mem::replace(&mut *lock(way), Way::Gone) {
        voice.hang_up();
    }
}

/// Takes in all screens until there are no more or nobody follows them.
fn follow(
    way: &Mutex<Way>,
    feed: &Feed<Screen>,
    mut frames: Frames,
    memory: Option<&[File; PIECES]>,
) -> io::Result<()> {
    let mut last = None;
    for turn in 0.. {
        let (_, said) = frames.next()?;
        let (length, said) = said.split_first_chunk().ok_or(io::ErrorKind::InvalidData)?;
        let length = u64::from_le_bytes(*length) as usize;
        let parts = said.split_at_checked(length);
        let (shown, following) = parts.ok_or(io::ErrorKind::InvalidData)?;
        let shown: Shown = serde_json::from_slice(shown)?;
        let pictures = match memory.filter(|_| shown.is_shared) {
            Some(memory) => Pictures::Shared(&memory[turn % PIECES]),
            None => Pictures::Following(following),
        };
        last = match shown.picture {
            Main::None => None,
            Main::Same => last,
            Main::New(place) => Some(pictures.at(&place)?),
        };
        let popups = shown.popups.into_iter();
        let popups = popups.map(|(at, place)| {
            let picture = pictures.at(&place)?;
            Ok(Popup { at, picture })
        });
        let screen = Screen {
            picture: last.clone(),
            popups: popups.collect::<io::Result<_>>()?,
            cursor: shown.cursor.parse().unwrap_or(CursorIcon::Default).name(),
            caret: shown.caret,
        };
        say(way, &Said::Copied);
        if !feed.tell(|news| *news = Some(screen)) {
            break;
        }
    }
    Ok(())
}

/// Where the window finds the pictures of a screen.
enum Pictures<'a> {
    Shared(&'a File),
    Following(&'a [u8]),
}

impl Pictures<'_> {
    fn at(&self, place: &Place) -> io::Result<Arc<Picture>> {
        let (width, height) = (place.width, place.height);
        let raw_length = width as usize * height as usize * 4;
        let pixels = match self {
            #[cfg(unix)]
            Self::Shared(memory) => {
                let mut pixels = vec![0; raw_length];
                memory.read_exact_at(&mut pixels, START + place.at)?;
                pixels
            }
            #[cfg(windows)]
            Self::Shared(_memory) => return Err(io::ErrorKind::Unsupported.into()),
            Self::Following(all) => {
                let begun = all.get(place.at as usize..);
                let slice = begun
                    .and_then(|it| it.get(..place.length as usize))
                    .ok_or(io::ErrorKind::UnexpectedEof)?;
                if place.compressed {
                    let (header, decoded) = qoi::decode_to_vec(slice)
                        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                    if (header.width, header.height) != (width, height)
                        || decoded.len() != raw_length
                    {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    decoded
                } else {
                    if slice.len() != raw_length {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    slice.to_vec()
                }
            }
        };
        Ok(Arc::new(Picture {
            width,
            height,
            pixels,
        }))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
