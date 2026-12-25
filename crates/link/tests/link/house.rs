//! A service, and the windows it has.

use std::{
    io,
    os::unix::net::UnixStream,
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
};

use mia_domain::Workbench;
use mia_engine::Follower;
use mia_link::{Build, Called, Caller, Heard, Reply, Service, WindowId, Windows, call};
use serde_json::{Value, json};
use tempfile::TempDir;
use tungstenite::{Message, WebSocket};

use crate::{
    agent::PATIENCE,
    bench::{Bench, follow},
};

pub struct House {
    pub bench: Bench,
    pub windows: Windows,
    pub heard: Receiver<Heard>,
    pub run: Arc<TempDir>,
}

impl House {
    /// The service of a new mia.
    pub fn new() -> Self {
        let house = Self::without_data();
        house.windows.show(Ok(house.bench.engine.clone()));
        house
    }

    /// One that has not said yet whether it can use its data.
    pub fn without_data() -> Self {
        let run = Arc::new(tempfile::tempdir().unwrap());
        let (windows, heard) = admit(run.path());
        Self {
            bench: Bench::new(),
            windows,
            heard,
            run,
        }
    }

    pub fn caller(&self) -> Caller {
        reach(self.run.path())
    }

    /// A window whose service nobody starts again.
    pub fn window(&self) -> Service {
        let revive = || Err(io::Error::other("nobody does that"));
        self.window_with(revive, |_, _| {})
    }

    pub fn window_with(
        &self,
        revive: impl Fn() -> io::Result<()> + Send + 'static,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> Service {
        let window = self.caller().open_window(revive, hear).unwrap();
        self.opens();
        window
    }

    /// The next thing that is heard is that a window is open.
    #[track_caller]
    pub fn opens(&self) -> WindowId {
        match self.hears() {
            Heard::Opened(window) => window,
            _ => panic!("no window has opened"),
        }
    }

    #[track_caller]
    pub fn closes(&self) -> WindowId {
        match self.hears() {
            Heard::Closed(window) => window,
            _ => panic!("no window has closed"),
        }
    }

    #[track_caller]
    pub fn hears(&self) -> Heard {
        let heard = self.heard.recv_timeout(PATIENCE);
        heard.expect("the service hears something")
    }
}

/// Opens the door of a service.
pub fn admit(run: &Path) -> (Windows, Receiver<Heard>) {
    let (sender, heard) = mpsc::channel();
    let hear = move |heard| drop(sender.send(heard));
    (Windows::admit(run, build(), hear).unwrap(), heard)
}

pub fn build() -> Build {
    Build::of_this_program().unwrap()
}

#[track_caller]
pub fn reach(run: &Path) -> Caller {
    match call(run, &build()).unwrap() {
        Called::Service(caller) => caller,
        Called::Nobody => panic!("nobody answers"),
        Called::Other(build) => panic!("{build:?} answers"),
    }
}

/// What a window sees of something it follows.
pub struct Sees<T>(pub Receiver<T>);

impl<T: Send + 'static> Sees<T> {
    pub fn new(follower: Follower<T>) -> Self {
        Self(follow(follower))
    }

    #[track_caller]
    pub fn next(&self) -> T {
        self.0.recv_timeout(PATIENCE).expect("there is news")
    }

    /// Waits until what is seen is as described.
    #[track_caller]
    pub fn until(&self, mut description: impl FnMut(&T) -> bool) -> T {
        loop {
            let news = self.next();
            if description(&news) {
                return news;
            }
        }
    }

    /// Whether it comes to an end, after all that is still to come.
    pub fn is_over(&self) -> bool {
        loop {
            match self.0.recv_timeout(PATIENCE) {
                Ok(_) => {}
                Err(error) => return error == mpsc::RecvTimeoutError::Disconnected,
            }
        }
    }
}

/// The workbench of a window as soon as it is the same as the engine's.
#[track_caller]
pub fn sees_the_same(window: &Service, house: &Bench) -> Arc<Workbench> {
    let now = house.now();
    let seen = Sees::new(window.workbench()).until(|seen| seen.as_ref() == Ok(&now));
    seen.unwrap()
}

/// A caller that says of itself what it likes, and wants this.
pub fn rude(run: &Path, build: &Build, purpose: &str) -> WebSocket<UnixStream> {
    let stream = UnixStream::connect(run.join("window.sock")).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let (mut socket, _) = tungstenite::client("ws://mia", stream).unwrap();
    let hello = json!({ "mia": build }).to_string();
    for said in [hello.as_str(), purpose] {
        socket.send(frame(0, said.as_bytes())).unwrap();
    }
    socket
}

/// One message of the link.
pub fn frame(number: u64, said: &[u8]) -> Message {
    [&number.to_le_bytes()[..], said].concat().into()
}

/// Waits until the other end hangs up.
pub fn is_left(mut socket: WebSocket<UnixStream>) {
    while socket.read().is_ok() {}
}

/// Something to be passed on once, from a closure that can be called often.
pub fn once<T>(it: T) -> impl Fn() -> T {
    let it = Mutex::new(Some(it));
    move || it.lock().unwrap().take().expect("this happens once")
}
