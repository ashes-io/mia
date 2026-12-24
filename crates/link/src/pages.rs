//! Pages of the browser in front of windows. Each page that a window shows has a connection of its
//! own, so that its large pictures hold nothing else up.
//!
//! A picture does not go through the socket. The service writes it into memory that both ends
//! have, and says that it is there; the window copies it and says that the memory is free again.
//! There are two pieces of memory, so one can be filled while the other is read.

use std::{
    fs::File,
    io,
    net::Shutdown,
    os::{
        fd::OwnedFd,
        unix::{fs::FileExt as _, net::UnixStream},
    },
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};

use async_channel::Receiver;
use cursor_icon::CursorIcon;
use mia_browser::{
    Event, Events, Go, Input, PageId, Picture, Point, Popup, Rect, Screen, Size, View,
};
use mia_domain::any_path;
use mia_engine::{Feed, Follower};
use rustix::fs::{MemfdFlags, memfd_create};
use serde::{Deserialize, Serialize};

use crate::{
    errands::{Errands, Voice},
    frames::{Frame, Frames, WithFiles},
};

/// What a window says to a page.
#[derive(Serialize, Deserialize)]
enum Said {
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
    /// It has copied a screen, and the memory in which that was is free.
    Copied,
}

/// What the service says of a [`Screen`].
#[derive(Serialize, Deserialize)]
struct Shown {
    picture: Main,
    popups: Vec<(Point, Place)>,
    cursor: String,
    caret: Option<Rect>,
}

/// The picture of the page itself.
#[derive(Serialize, Deserialize)]
enum Main {
    None,
    /// The one of the last screen.
    Same,
    New(Place),
}

/// Where a picture is in the memory.
#[derive(Serialize, Deserialize)]
struct Place {
    at: u64,
    width: u32,
    height: u32,
}

/// How many pieces of memory there are. They are used in turns.
const PIECES: usize = 2;

/// Shows a page to a window until that has enough. This is the service's end.
pub fn show(
    page: PageId,
    view: View,
    events: Events,
    stream: UnixStream,
    mut frames: Frames,
) -> io::Result<()> {
    let voice = Arc::new(Voice::new(stream));
    let errands = Errands::new(voice.clone())?;
    let view = Arc::new(view);
    let (free, freed) = async_channel::bounded(PIECES);
    for _ in 0..PIECES {
        let _ = free.try_send(());
    }
    let memory = Memory::new()?;
    let task = tell(page, view.clone(), events, memory, voice, freed);
    errands.begin(0, Box::pin(task));

    while let Ok((_, said)) = frames.next()
        && let Ok(said) = serde_json::from_slice(&said)
    {
        match said {
            Said::Resize(size) => view.resize(size),
            Said::Input(input) => view.input(input),
            Said::Offer(text) => view.offer(text),
            Said::Go(to) => view.go(to),
            Said::TakeControl => view.take_control(),
            Said::Answer { accept, text } => view.answer(accept, text),
            Said::GiveFiles(files) => view.give_files(&files),
            Said::Copied => drop(free.try_send(())),
        }
    }
    Ok(())
}

/// Tells how the page looks whenever that has changed and there is memory for it.
async fn tell(
    page: PageId,
    view: Arc<View>,
    events: Events,
    mut memory: Memory,
    voice: Arc<Voice>,
    free: Receiver<()>,
) {
    while free.recv().await.is_ok() {
        if memory.show(&view.screen(), &voice).is_err() {
            break;
        }
        loop {
            match events.next().await {
                Some(Event::Drawn(it)) if it == page => break,
                Some(Event::Died) | None => return voice.hang_up(),
                Some(_) => {}
            }
        }
    }
    voice.hang_up();
}

/// The memory from the side that writes.
struct Memory {
    pieces: [File; PIECES],
    /// How many screens there have been.
    turn: usize,
    /// The last picture of the page.
    last: Option<Arc<Picture>>,
}

impl Memory {
    fn new() -> io::Result<Self> {
        let piece = || io::Result::Ok(memfd_create("mia page", MemfdFlags::CLOEXEC)?.into());
        Ok(Self {
            pieces: [piece()?, piece()?],
            turn: 0,
            last: None,
        })
    }

    fn show(&mut self, screen: &Screen, voice: &Voice) -> io::Result<()> {
        let piece = &self.pieces[self.turn % PIECES];
        let mut end = 0;
        let mut put = |picture: &Picture| {
            let (at, width, height) = (end, picture.width, picture.height);
            piece.write_all_at(&picture.pixels, at)?;
            end += picture.pixels.len() as u64;
            io::Result::Ok(Place { at, width, height })
        };
        let picture = match &screen.picture {
            None => Main::None,
            Some(it) if self.last.as_ref().is_some_and(|last| Arc::ptr_eq(last, it)) => Main::Same,
            Some(it) => Main::New(put(it)?),
        };
        let popups = screen.popups.iter();
        let popups = popups.map(|popup| Ok((popup.at, put(&popup.picture)?)));
        let shown = Shown {
            picture,
            popups: popups.collect::<io::Result<_>>()?,
            cursor: screen.cursor.into(),
            caret: screen.caret,
        };
        let frame = Frame::new(0, &shown).expect("this is plain data");
        if self.turn < PIECES {
            voice.send_with(&piece.try_clone()?.into(), &frame);
        } else {
            voice.send(&frame);
        }
        self.last.clone_from(&screen.picture);
        self.turn += 1;
        Ok(())
    }
}

/// One page in front of the user. It draws while this lives and its screens are followed.
///
/// Its methods do what those of [`mia_browser::View`] do.
pub struct PageView(Arc<Mutex<Way>>);

/// The way to the page.
enum Way {
    /// It is not found yet. This has been said meanwhile.
    Sought(Vec<Frame>),
    Found(UnixStream),
    Gone,
}

impl PageView {
    /// `find` reaches the service and says which page is wanted.
    pub(crate) fn open(
        find: impl FnOnce() -> io::Result<(UnixStream, Frames)> + Send + 'static,
    ) -> (Self, Follower<Screen>) {
        let (feed, follower) = Feed::new();
        let way = Arc::new(Mutex::new(Way::Sought(Vec::new())));
        let view = Self(way.clone());
        // Without the thread there is no page, and the follower is told so.
        let _ = thread::Builder::new().name("page".into()).spawn(move || {
            if let Ok((stream, frames)) = find()
                && begin(&way, stream)
            {
                // It ends with the page or with the view, and nobody has to know which.
                let _ = follow(&way, &feed, frames.with_files());
            }
            leave(&way);
        });
        (view, follower)
    }

    pub fn resize(&self, size: Size) {
        say(&self.0, &Said::Resize(size));
    }

    pub fn input(&self, input: Input) {
        say(&self.0, &Said::Input(input));
    }

    pub fn offer(&self, text: String) {
        say(&self.0, &Said::Offer(text));
    }

    pub fn go(&self, to: Go) {
        say(&self.0, &Said::Go(to));
    }

    pub fn take_control(&self) {
        say(&self.0, &Said::TakeControl);
    }

    pub fn answer(&self, accept: bool, text: Option<String>) {
        say(&self.0, &Said::Answer { accept, text });
    }

    pub fn give_files(&self, files: Vec<PathBuf>) {
        say(&self.0, &Said::GiveFiles(files));
    }
}

impl Drop for PageView {
    fn drop(&mut self) {
        leave(&self.0);
    }
}

/// Says what has waited until now. False if the view is gone already.
fn begin(way: &Mutex<Way>, stream: UnixStream) -> bool {
    let mut way = lock(way);
    let Way::Sought(waiting) = &*way else {
        return false;
    };
    let is_there = waiting.iter().all(|frame| frame.send(&stream).is_ok());
    *way = Way::Found(stream);
    is_there
}

fn say(way: &Mutex<Way>, said: &Said) {
    let frame = Frame::new(0, said).expect("this is plain data");
    match &mut *lock(way) {
        Way::Sought(waiting) => waiting.push(frame),
        Way::Found(stream) => {
            if frame.send(stream).is_err() {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
        Way::Gone => {}
    }
}

fn leave(way: &Mutex<Way>) {
    if let Way::Found(stream) = std::mem::replace(&mut *lock(way), Way::Gone) {
        let _ = stream.shutdown(Shutdown::Both);
    }
}

/// Takes in all screens until there are no more or nobody follows them.
fn follow(way: &Mutex<Way>, feed: &Feed<Screen>, mut frames: Frames<WithFiles>) -> io::Result<()> {
    let mut pieces = Vec::<File>::new();
    let mut last = None;
    for turn in 0.. {
        let (_, shown) = frames.next()?;
        if turn < PIECES {
            let piece: Option<OwnedFd> = frames.file();
            pieces.push(piece.ok_or(io::ErrorKind::InvalidData)?.into());
        }
        let shown: Shown = serde_json::from_slice(&shown)?;
        let piece = &pieces[turn % PIECES];
        last = match shown.picture {
            Main::None => None,
            Main::Same => last,
            Main::New(place) => Some(place.read(piece)?),
        };
        let popups = shown.popups.into_iter();
        let popups = popups.map(|(at, place)| {
            let picture = place.read(piece)?;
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

impl Place {
    fn read(&self, piece: &File) -> io::Result<Arc<Picture>> {
        let (width, height) = (self.width, self.height);
        let mut pixels = vec![0; width as usize * height as usize * 4];
        piece.read_exact_at(&mut pixels, self.at)?;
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
