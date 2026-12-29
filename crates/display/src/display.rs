use crate::screen::WindowId;

/// Something about the display is different now.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The program wants a window to fill only a part of the screen. It fills all of it still.
    WantsLess(WindowId),
    /// A window has another title. The program chooses it for its own reasons.
    Titled(WindowId),
    /// A window shows something else.
    Drawn(WindowId),
    /// The user copied this text in one of the windows.
    Copied(String),
}

#[cfg(unix)]
mod unix {
    use std::{
        collections::BTreeMap,
        io,
        os::{fd::OwnedFd, unix::net::UnixStream},
        sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
        thread,
    };

    use rustix::event::{EventfdFlags, PollFd, PollFlags, eventfd, poll};

    use super::Change;
    use crate::{
        desk::Desk,
        screen::{MenuKey, Modifiers, Point, Pointer, Screen, Size, WindowId},
    };

    pub(crate) enum Command {
        Resize(WindowId, Size),
        Wake(WindowId),
        Sleep(WindowId),
        Focus(WindowId),
        Point(WindowId, Point, Pointer, Modifiers),
        Key(WindowId, MenuKey),
        Offer(String),
        Then(WindowId, Deed),
        Close,
    }

    /// Something to do later.
    pub(crate) type Deed = Box<dyn FnOnce() + Send>;

    /// A display with a single client. Dropping it takes the display away from its program.
    pub struct Display {
        shared: Arc<Shared>,
        commands: Commands,
    }

    /// What the callers and the thread that serves the program both use.
    pub(crate) struct Shared {
        screens: Mutex<BTreeMap<WindowId, Screen>>,
        changed: Box<dyn Fn(Change) + Send + Sync>,
    }

    #[derive(Clone)]
    struct Commands {
        sender: mpsc::Sender<Command>,
        wake: Arc<OwnedFd>,
    }

    /// The window draws while one of these lives.
    #[must_use]
    pub struct Awake {
        window: WindowId,
        commands: Commands,
    }

    impl Display {
        /// Opens a display for the program that gets the returned socket. Wayland programs look for
        /// its number in the variable `WAYLAND_SOCKET`.
        ///
        /// `changed` is called on the threads of the display and must not block.
        pub fn open(
            changed: impl Fn(Change) + Send + Sync + 'static,
        ) -> io::Result<(Self, UnixStream)> {
            let (ours, theirs) = UnixStream::pair()?;
            let (sender, received) = mpsc::channel();
            let wake = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
            let shared = Arc::new(Shared {
                screens: Mutex::default(),
                changed: Box::new(changed),
            });
            let (mut desk, mut wayland) = Desk::new(ours, shared.clone())?;
            let commands = Commands {
                sender,
                wake: wake.clone(),
            };
            thread::Builder::new()
                .name("display".into())
                .spawn(move || {
                    loop {
                        // Fails once the program has gone; its windows are closed by then.
                        let _ = wayland.flush_clients();
                        let mut sources = [
                            PollFd::new(&wayland, PollFlags::IN),
                            PollFd::new(&*wake, PollFlags::IN),
                        ];
                        // An interrupted wait only means looking around once more.
                        let _ = poll(&mut sources, None);
                        let _ = rustix::io::read(&*wake, &mut [0u8; 8]);
                        loop {
                            match received.try_recv() {
                                Ok(Command::Close) => return,
                                Ok(command) => desk.obey(command),
                                Err(_) => break,
                            }
                        }
                        if wayland.dispatch_clients(&mut desk).is_err() {
                            return;
                        }
                        desk.fetch_copied();
                    }
                })?;
            Ok((Self { shared, commands }, theirs))
        }

        /// What a window shows, or `None` if it has closed.
        pub fn screen(&self, window: WindowId) -> Option<Screen> {
            self.shared.screens().get(&window).cloned()
        }

        pub fn resize(&self, window: WindowId, size: Size) {
            self.commands.send(Command::Resize(window, size));
        }

        /// Lets a window draw. Without this it is still, which costs nothing, and what the program
        /// does to it waits.
        pub fn wake(&self, window: WindowId) -> Awake {
            self.commands.send(Command::Wake(window));
            Awake {
                window,
                commands: self.commands.clone(),
            }
        }

        /// Makes a window the one the user types in.
        pub fn focus(&self, window: WindowId) {
            self.commands.send(Command::Focus(window));
        }

        /// Moves the mouse to a place in a window, or to the popup that lies there, and does
        /// something with it, while these keys are held.
        pub fn point(&self, window: WindowId, at: Point, pointer: Pointer, held: Modifiers) {
            self.commands
                .send(Command::Point(window, at, pointer, held));
        }

        /// Presses and releases a key for the list or menu that is open.
        pub fn press(&self, window: WindowId, key: MenuKey) {
            self.commands.send(Command::Key(window, key));
        }

        /// Puts text on the display's own clipboard, so that the program can paste it.
        pub fn offer(&self, text: String) {
            self.commands.send(Command::Offer(text));
        }

        /// Does something as soon as a window has taken in all that was done to it before. This keeps
        /// the order when the program is also reached in another way. `deed` runs on the thread of
        /// the display and must not block.
        pub fn then(&self, window: WindowId, deed: impl FnOnce() + Send + 'static) {
            self.commands.send(Command::Then(window, Box::new(deed)));
        }
    }

    impl Drop for Display {
        fn drop(&mut self) {
            self.commands.send(Command::Close);
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            self.commands.send(Command::Sleep(self.window));
        }
    }

    impl Commands {
        /// Does nothing once the display is gone.
        fn send(&self, command: Command) {
            if self.sender.send(command).is_ok() {
                // Fails only when a wake-up is already due.
                let _ = rustix::io::write(&self.wake, &1u64.to_ne_bytes());
            }
        }
    }

    impl Shared {
        pub fn screens(&self) -> MutexGuard<'_, BTreeMap<WindowId, Screen>> {
            self.screens.lock().unwrap_or_else(PoisonError::into_inner)
        }

        pub fn tell(&self, change: Change) {
            (self.changed)(change);
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{
        collections::BTreeMap,
        io,
        sync::{
            Mutex, MutexGuard, PoisonError,
            atomic::{AtomicU32, Ordering},
        },
    };

    use super::Change;
    use crate::screen::{MenuKey, Modifiers, Point, Pointer, Screen, Size, WindowId};

    /// A headless display stub for Windows, where Chromium runs with `--headless=new` over CDP.
    pub struct Display {
        screens: Mutex<BTreeMap<WindowId, Screen>>,
        next_window: AtomicU32,
        _changed: Box<dyn Fn(Change) + Send + Sync>,
    }

    /// The window draws while one of these lives.
    #[must_use]
    pub struct Awake {
        _private: (),
    }

    impl Display {
        pub fn open(changed: impl Fn(Change) + Send + Sync + 'static) -> io::Result<(Self, ())> {
            Ok((
                Self {
                    screens: Mutex::default(),
                    next_window: AtomicU32::new(0),
                    _changed: Box::new(changed),
                },
                (),
            ))
        }

        /// Registers a logical window for a headless browser target.
        pub fn add_window(&self) -> WindowId {
            let id = WindowId(self.next_window.fetch_add(1, Ordering::Relaxed) + 1);
            self.screens().insert(id, Screen::default());
            id
        }

        pub fn screen(&self, window: WindowId) -> Option<Screen> {
            self.screens().get(&window).cloned()
        }

        pub fn resize(&self, _window: WindowId, _size: Size) {}

        pub fn wake(&self, _window: WindowId) -> Awake {
            Awake { _private: () }
        }

        pub fn focus(&self, _window: WindowId) {}

        pub fn point(&self, _window: WindowId, _at: Point, _pointer: Pointer, _held: Modifiers) {}

        pub fn press(&self, _window: WindowId, _key: MenuKey) {}

        pub fn offer(&self, _text: String) {}

        pub fn then(&self, _window: WindowId, deed: impl FnOnce() + Send + 'static) {
            deed();
        }

        fn screens(&self) -> MutexGuard<'_, BTreeMap<WindowId, Screen>> {
            self.screens.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }
}

#[cfg(unix)]
pub use unix::{Awake, Display};
#[cfg(unix)]
pub(crate) use unix::{Command, Deed, Shared};
#[cfg(windows)]
pub use windows::{Awake, Display};
