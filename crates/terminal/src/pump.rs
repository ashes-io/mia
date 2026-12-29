use serde::{Deserialize, Serialize};

/// How a program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exit {
    /// By itself, with this exit code.
    Code(i32),
    /// Killed by this signal.
    Signal(i32),
}

#[cfg(unix)]
mod unix {
    use std::{
        collections::VecDeque,
        fs::File,
        io::{self, Read as _, Write as _},
        os::fd::{AsFd as _, OwnedFd},
        sync::{Arc, mpsc},
        thread,
        time::{Duration, Instant},
    };

    use alacritty_terminal::tty::Pty;
    use rustix::{
        event::{EventfdFlags, PollFd, PollFlags, eventfd, poll},
        process::{Pid, PidfdFlags, WaitId, WaitIdOptions, pidfd_open, waitid},
        time::Timespec,
    };

    use super::Exit;
    use crate::{
        events::Event,
        relay::Said,
        session::{Process, Session},
        terminal::{Shared, lock},
    };

    pub(crate) enum Request {
        Write(Vec<u8>),
        /// Ask the program to end, and kill it if it takes longer than this.
        Stop(Duration),
    }

    /// The way to ask the thread that serves a program for something.
    pub(crate) struct Requests {
        sender: mpsc::Sender<Request>,
        wake: Arc<OwnedFd>,
    }

    /// The other end of `Requests`.
    pub(crate) struct Requested {
        receiver: mpsc::Receiver<Request>,
        wake: Arc<OwnedFd>,
    }

    impl Requests {
        pub fn new() -> io::Result<(Self, Requested)> {
            let (sender, receiver) = mpsc::channel();
            let wake = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
            Ok((
                Self {
                    sender,
                    wake: wake.clone(),
                },
                Requested { receiver, wake },
            ))
        }

        /// Does nothing once the program has ended.
        pub fn send(&self, request: Request) {
            if self.sender.send(request).is_ok() {
                // Fails only when a wake-up is already due.
                let _ = rustix::io::write(&self.wake, &1u64.to_ne_bytes());
            }
        }
    }

    /// How much output is read before the screen is updated and others get to look at it.
    const CHUNK: usize = 64 * 1024;

    /// Every program that closed its side of the PTY has either ended or may open it again.
    const REOPEN_CHECK: Duration = Duration::from_millis(50);

    /// How long what a program left running may take to end once the program itself has.
    const LEFTOVERS_GRACE: Duration = Duration::from_secs(1);

    /// How soon after killing a program to look for processes it started in the meantime.
    const KILL_AGAIN: Duration = Duration::from_millis(100);

    /// The thread that serves one program: it reads its output, writes its input and sees it end.
    pub(crate) struct Pump {
        pty: Pty,
        /// The program's output and input.
        stream: File,
        child: OwnedFd,
        shared: Arc<Shared>,
        requested: Requested,
        unsent: VecDeque<u8>,
        session: Session,
        /// The processes that have been asked to end.
        asked: Vec<Process>,
        /// When to stop asking and kill them.
        kill_at: Option<Instant>,
        /// No program has the PTY open, so waiting for output would return at once.
        hung_up: bool,
    }

    impl Pump {
        pub fn start(pty: Pty, shared: Arc<Shared>, requested: Requested) -> io::Result<()> {
            let leader = Pid::from_child(pty.child());
            let child = pidfd_open(leader, PidfdFlags::empty())?;
            let pump = Self {
                stream: pty.file().try_clone()?,
                pty,
                child,
                shared,
                requested,
                unsent: VecDeque::new(),
                session: Session::new(leader),
                asked: Vec::new(),
                kill_at: None,
                hung_up: false,
            };
            thread::Builder::new()
                .name("terminal".into())
                .spawn(|| pump.run())?;
            Ok(())
        }

        fn run(mut self) {
            let mut buffer = vec![0; CHUNK];
            let exit = loop {
                self.wait();
                self.handle_requests();
                self.write_input();
                self.read_output(&mut buffer);
                self.kill_if_due();
                if let Some(exit) = self.exit() {
                    break exit;
                }
            };
            // The program's last words. Something it left running could go on forever.
            for _ in 0..16 {
                if !self.read_output(&mut buffer) {
                    break;
                }
            }
            {
                let mut reader = lock(&self.shared.reader);
                reader.flush(&self.shared);
                self.shared.end_ongoing_status();
                let _ = self.shared.exit.set(exit);
                reader.relays.tell(Said::Exited(exit));
            }
            self.shared.followers.tell(Event::Screen);
            self.shared.followers.tell(Event::Exited(exit));
            self.end_leftovers();
            // Dropping the PTY signals the program's process id and then frees that id.
            drop(self.pty);
            let _ = self.shared.gone.set(exit);
        }

        /// Sleeps until there is something to do.
        fn wait(&self) {
            let now = Instant::now();
            let synchronised = lock(&self.shared.reader).is_due_at();
            let reopen = self.hung_up.then(|| now + REOPEN_CHECK);
            let timeout = [synchronised, reopen, self.kill_at]
                .into_iter()
                .flatten()
                .min();
            let timeout =
                timeout.and_then(|at| Timespec::try_from(at.saturating_duration_since(now)).ok());

            let mut interest = PollFlags::IN;
            interest.set(PollFlags::OUT, !self.unsent.is_empty());
            let mut sources = [
                PollFd::new(&self.stream, interest),
                PollFd::new(&*self.requested.wake, PollFlags::IN),
                PollFd::new(&self.child, PollFlags::IN),
            ];
            // An interrupted wait only means looking around once more.
            let _ = poll(&mut sources[usize::from(self.hung_up)..], timeout.as_ref());
        }

        fn handle_requests(&mut self) {
            let _ = rustix::io::read(&*self.requested.wake, &mut [0u8; 8]);
            while let Ok(request) = self.requested.receiver.try_recv() {
                match request {
                    Request::Write(bytes) => self.unsent.extend(bytes),
                    Request::Stop(grace) => {
                        if self.kill_at.is_none() {
                            self.ask_to_end();
                        }
                        let kill_at = Instant::now() + grace;
                        self.kill_at = Some(self.kill_at.map_or(kill_at, |at| at.min(kill_at)));
                    }
                }
            }
        }

        fn ask_to_end(&mut self) {
            let processes = self.session.processes();
            processes.iter().for_each(Process::ask_to_end);
            self.asked.extend(processes);
        }

        fn kill_if_due(&mut self) {
            let now = Instant::now();
            if self.kill_at.is_some_and(|at| at <= now) {
                self.session.processes().iter().for_each(Process::kill);
                self.kill_at = Some(now + KILL_AGAIN);
            }
        }

        /// Ends what the program left running, once it has ended itself.
        fn end_leftovers(&mut self) {
            let deadline = self.kill_at.unwrap_or_else(|| {
                self.ask_to_end();
                Instant::now() + LEFTOVERS_GRACE
            });
            self.asked.retain(|process| !process.ends_by(deadline));
            self.asked.extend(self.session.processes());
            self.asked.iter().for_each(Process::kill);
            // Killed is not gone yet, but a process stuck in the kernel is not worth waiting for.
            let deadline = Instant::now() + LEFTOVERS_GRACE;
            self.asked.retain(|process| !process.ends_by(deadline));
        }

        fn write_input(&mut self) {
            while !self.unsent.is_empty() {
                match self.stream.write(self.unsent.as_slices().0) {
                    Ok(written) => drop(self.unsent.drain(..written)),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    // Full for now, or nobody is left to read it.
                    Err(_) => break,
                }
            }
        }

        /// Brings the screen up to date. Returns whether there was any output.
        fn read_output(&mut self, buffer: &mut [u8]) -> bool {
            self.hung_up = false;
            let mut filled = 0;
            while filled < buffer.len() {
                match self.stream.read(&mut buffer[filled..]) {
                    Ok(0) => break,
                    Ok(read) => filled += read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => {
                        self.hung_up = error.kind() != io::ErrorKind::WouldBlock;
                        break;
                    }
                }
            }

            let output = &buffer[..filled];
            let mut reader = lock(&self.shared.reader);
            let answers = if !output.is_empty() {
                reader.read(&self.shared, output)
            } else if reader.is_due_at().is_some_and(|at| at <= Instant::now()) {
                reader.flush(&self.shared)
            } else {
                Vec::new()
            };
            drop(reader);
            self.unsent.extend(answers);
            self.write_input();
            !output.is_empty()
        }

        /// How the program ended, if it has. Its process id stays reserved until the PTY is dropped.
        fn exit(&self) -> Option<Exit> {
            let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
            let status = waitid(WaitId::PidFd(self.child.as_fd()), options).ok()??;
            status
                .exit_status()
                .map(Exit::Code)
                .or_else(|| status.terminating_signal().map(Exit::Signal))
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{
        collections::VecDeque,
        io::{self, Read as _, Write as _},
        num::{NonZeroU32, NonZeroUsize},
        os::windows::process::CommandExt as _,
        process::{Command, Stdio},
        sync::{Arc, mpsc},
        thread,
        time::{Duration, Instant},
    };

    use alacritty_terminal::{
        event::{OnResize as _, WindowSize},
        tty::{ChildEvent, EventedPty as _, EventedReadWrite as _, Pty},
    };
    use polling::{Event as PollEvent, Events as PollEvents, PollMode, Poller};

    use super::Exit;
    use crate::{
        events::Event,
        relay::Said,
        terminal::{Shared, lock},
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CHUNK: usize = 64 * 1024;
    const KILL_AGAIN: Duration = Duration::from_millis(100);

    pub(crate) enum Request {
        Write(Vec<u8>),
        Resize(WindowSize),
        Stop(Duration),
    }

    pub(crate) struct Requests {
        sender: mpsc::Sender<Request>,
        wake: Arc<Poller>,
    }

    pub(crate) struct Requested {
        receiver: mpsc::Receiver<Request>,
        wake: Arc<Poller>,
    }

    impl Requests {
        pub fn new() -> io::Result<(Self, Requested)> {
            let (sender, receiver) = mpsc::channel();
            let wake = Arc::new(Poller::new()?);
            Ok((
                Self {
                    sender,
                    wake: wake.clone(),
                },
                Requested { receiver, wake },
            ))
        }

        pub fn send(&self, request: Request) {
            if self.sender.send(request).is_ok() {
                let _ = self.wake.notify();
            }
        }
    }

    pub(crate) struct Pump {
        pty: Pty,
        pid: Option<NonZeroU32>,
        shared: Arc<Shared>,
        requested: Requested,
        unsent: VecDeque<u8>,
        kill_at: Option<Instant>,
        writable: bool,
    }

    impl Pump {
        pub fn start(mut pty: Pty, shared: Arc<Shared>, requested: Requested) -> io::Result<()> {
            let pid = pty.child_watcher().pid();
            pty.reregister(&requested.wake, PollEvent::readable(0), PollMode::Level)?;
            let pump = Self {
                pty,
                pid,
                shared,
                requested,
                unsent: VecDeque::new(),
                kill_at: None,
                writable: false,
            };
            thread::Builder::new()
                .name("terminal".into())
                .spawn(|| pump.run())?;
            Ok(())
        }

        fn run(mut self) {
            let mut buffer = vec![0; CHUNK];
            let mut events = PollEvents::with_capacity(NonZeroUsize::new(64).expect("non-zero"));
            let exit = loop {
                self.wait(&mut events);
                self.handle_requests();
                self.write_input();
                self.read_output(&mut buffer);
                self.kill_if_due();
                if let Some(exit) = self.exit() {
                    break exit;
                }
            };
            for _ in 0..32 {
                if !self.read_output(&mut buffer) {
                    break;
                }
            }
            {
                let mut reader = lock(&self.shared.reader);
                reader.flush(&self.shared);
                self.shared.end_ongoing_status();
                let _ = self.shared.exit.set(exit);
                reader.relays.tell(Said::Exited(exit));
            }
            self.shared.followers.tell(Event::Screen);
            self.shared.followers.tell(Event::Exited(exit));
            let _ = self.pty.deregister(&self.requested.wake);
            kill_tree(self.pid);
            while self.pty.reader().read(&mut buffer).is_ok_and(|n| n > 0) {}
            drop(self.pty);
            let _ = self.shared.gone.set(exit);
        }

        fn wait(&mut self, events: &mut PollEvents) {
            let needs_write = !self.unsent.is_empty();
            if needs_write != self.writable {
                self.writable = needs_write;
                let interest = PollEvent::new(0, true, needs_write);
                let _ = self
                    .pty
                    .reregister(&self.requested.wake, interest, PollMode::Level);
            }
            let now = Instant::now();
            let synchronised = lock(&self.shared.reader).is_due_at();
            let timeout = [synchronised, self.kill_at]
                .into_iter()
                .flatten()
                .min()
                .map(|at| at.saturating_duration_since(now));
            events.clear();
            let _ = self.requested.wake.wait(events, timeout);
        }

        fn handle_requests(&mut self) {
            while let Ok(request) = self.requested.receiver.try_recv() {
                match request {
                    Request::Write(bytes) => self.unsent.extend(bytes),
                    Request::Resize(window_size) => self.pty.on_resize(window_size),
                    Request::Stop(_grace) => {
                        kill_tree(self.pid);
                        self.kill_at = Some(Instant::now() + KILL_AGAIN);
                    }
                }
            }
        }

        fn kill_if_due(&mut self) {
            let now = Instant::now();
            if self.kill_at.is_some_and(|at| at <= now) {
                kill_tree(self.pid);
                self.kill_at = Some(now + KILL_AGAIN);
            }
        }

        fn write_input(&mut self) {
            while !self.unsent.is_empty() {
                match self.pty.writer().write(self.unsent.as_slices().0) {
                    Ok(0) => break,
                    Ok(written) => drop(self.unsent.drain(..written)),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }

        fn read_output(&mut self, buffer: &mut [u8]) -> bool {
            let mut filled = 0;
            while filled < buffer.len() {
                match self.pty.reader().read(&mut buffer[filled..]) {
                    Ok(0) => break,
                    Ok(read) => filled += read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let output = &buffer[..filled];
            let mut reader = lock(&self.shared.reader);
            let answers = if !output.is_empty() {
                reader.read(&self.shared, output)
            } else if reader.is_due_at().is_some_and(|at| at <= Instant::now()) {
                reader.flush(&self.shared)
            } else {
                Vec::new()
            };
            drop(reader);
            self.unsent.extend(answers);
            self.write_input();
            !output.is_empty()
        }

        fn exit(&mut self) -> Option<Exit> {
            match self.pty.next_child_event()? {
                ChildEvent::Exited(status) => {
                    Some(Exit::Code(status.and_then(|s| s.code()).unwrap_or(1)))
                }
            }
        }
    }

    fn kill_tree(pid: Option<NonZeroU32>) {
        if let Some(pid) = pid {
            let _ = Command::new("taskkill")
                .args(["/F", "/T", "/PID", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
}

#[cfg(unix)]
pub(crate) use unix::{Pump, Request, Requests};
#[cfg(windows)]
pub(crate) use windows::{Pump, Request, Requests};
