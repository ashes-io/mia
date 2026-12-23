use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read as _, Write as _},
    os::fd::{AsFd as _, OwnedFd},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::Event as Report,
    tty::Pty,
    vte::{self, ansi::Processor},
};
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, eventfd, poll},
    process::{Pid, PidfdFlags, WaitId, WaitIdOptions, pidfd_open, waitid},
    time::Timespec,
};

use crate::{
    events::Event,
    session::{Process, Session},
    status::{Observer, Signal, Status},
    terminal::{Shared, lock},
};

/// How a program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// By itself, with this exit code.
    Code(i32),
    /// Killed by this signal.
    Signal(i32),
}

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
    /// What the emulator reported while reading output.
    reports: mpsc::Receiver<Report>,
    requested: Requested,
    emulator: Processor,
    /// Reads the same output as the emulator, for the signals the emulator does not know.
    observing: vte::Parser,
    observer: Observer,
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
    pub fn start(
        pty: Pty,
        shared: Arc<Shared>,
        reports: mpsc::Receiver<Report>,
        requested: Requested,
    ) -> io::Result<()> {
        let leader = Pid::from_child(pty.child());
        let child = pidfd_open(leader, PidfdFlags::empty())?;
        let pump = Self {
            stream: pty.file().try_clone()?,
            pty,
            child,
            shared,
            reports,
            requested,
            emulator: Processor::new(),
            observing: vte::Parser::new(),
            observer: Observer::default(),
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
        self.emulator.stop_sync(&mut *self.shared.term.lock());
        self.end_ongoing_status();
        let _ = self.shared.exit.set(exit);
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
        let synchronised = self.emulator.sync_timeout().sync_timeout();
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
        let synchronised = self.emulator.sync_timeout().sync_timeout();
        if !output.is_empty() {
            self.observing.advance(&mut self.observer, output);
            self.handle_signals();
            self.emulator.advance(&mut *self.shared.term.lock(), output);
            // What the program draws as one update is shown once it is complete.
            if self.emulator.sync_bytes_count() < filled {
                self.shared.followers.tell(Event::Screen);
            }
        } else if synchronised.is_some_and(|until| until <= Instant::now()) {
            self.emulator.stop_sync(&mut *self.shared.term.lock());
            self.shared.followers.tell(Event::Screen);
        }
        self.handle_reports();
        !output.is_empty()
    }

    fn handle_signals(&mut self) {
        for signal in std::mem::take(&mut self.observer.signals) {
            match signal {
                Signal::StatusQuery { bell } => {
                    let end = if bell { "\x07" } else { "\x1b\\" };
                    self.unsent.extend(format!("\x1b]7501;?{end}").into_bytes());
                }
                Signal::Status(status) => {
                    let typed = lock(&self.shared.input).typed;
                    self.set_status(status.map(|status| Status { typed, ..status }));
                }
                Signal::Notification { title, body } => {
                    self.shared
                        .followers
                        .tell(Event::Notification { title, body });
                }
                Signal::Prompt => self.end_ongoing_status(),
                Signal::Reset => self.set_status(None),
            }
        }
    }

    fn set_status(&self, status: Option<Status>) {
        *lock(&self.shared.status) = status.clone();
        self.shared.followers.tell(Event::Status(status));
    }

    fn end_ongoing_status(&self) {
        let ongoing = lock(&self.shared.status)
            .as_ref()
            .is_some_and(Status::is_ongoing);
        if ongoing {
            self.set_status(None);
        }
    }

    fn set_title(&self, title: Option<String>) {
        *lock(&self.shared.title) = title;
        self.shared.followers.tell(Event::Title);
    }

    /// Answers and passes on what the emulator reported.
    fn handle_reports(&mut self) {
        while let Ok(report) = self.reports.try_recv() {
            let answer = match report {
                Report::PtyWrite(answer) => answer,
                Report::Title(title) => {
                    self.set_title(Some(title));
                    continue;
                }
                Report::ResetTitle => {
                    self.set_title(None);
                    continue;
                }
                Report::Bell => {
                    self.shared.followers.tell(Event::Bell);
                    continue;
                }
                Report::ClipboardStore(_, text) => {
                    self.shared.followers.tell(Event::Copy(text));
                    continue;
                }
                Report::ColorRequest(index, format) => {
                    let palette = *lock(&self.shared.palette);
                    format(palette.entry(index, self.shared.term.lock().colors()))
                }
                Report::TextAreaSizeRequest(format) => {
                    format(lock(&self.shared.size).window_size())
                }
                _ => continue,
            };
            self.unsent.extend(answer.into_bytes());
        }
        self.write_input();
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
