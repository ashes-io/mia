//! Programs that mia talks to in lines over their standard input and output.

#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::{
    io::{self, BufRead as _, BufReader, Read, Write as _},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use mia_domain::Crash;
#[cfg(unix)]
use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, kill_process, kill_process_group, waitid,
};
use serde::Serialize;

use crate::{Leash, Speaker, Tap, reporter::Reporter};

/// What Mia is called where an agent wants to know who drives it. Agents tell it to their providers, so
/// it is never the name of another program.
pub const CLIENT: &str = "mia";

/// How long a program may take to end once it is asked to.
#[cfg(unix)]
const GRACE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How long a program may take to get ready. If it ends meanwhile, that is noticed at once, so this
/// is only for one that hangs. One that is slow because the computer is busy is not helped by
/// starting it again.
pub const PATIENCE: Duration = Duration::from_mins(10);

/// How much of what a program writes to its standard error is kept.
const LAST_WORDS: usize = 4 << 10;

/// How many lines of a program wait to be read before it has to wait itself.
const PENDING: usize = 256;

/// The way to talk to a running program. Dropping it ends the program and all it has started.
pub struct Program {
    shared: Arc<Shared>,
    /// Goes through a thread, so that nobody waits for a program that does not read.
    input: mpsc::Sender<Vec<u8>>,
    tap: Tap,
}

struct Shared {
    /// Taken out when the program is buried. Until then its process id is its own.
    child: Mutex<Option<Child>>,
    #[cfg(windows)]
    pid: u32,
    buried: Condvar,
    /// mia asked it to end.
    dismissed: AtomicBool,
}

/// What a program says.
pub struct Output {
    said: Receiver<Said>,
    tap: Tap,
}

pub enum Said {
    Line(String),
    /// The program is gone, and nothing follows. `None` if that was mia's wish.
    End(Option<Crash>),
}

impl Program {
    /// Runs the command until it ends by itself, is dropped or canceled.
    #[cfg(unix)]
    pub fn start(mut command: Command, leash: &Leash) -> io::Result<(Self, Output)> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        let (bear, born) = mpsc::sync_channel(1);
        // What `mia keep` becomes ends with the thread that has started it.
        let warden = thread::spawn(move || {
            let child = command.spawn();
            let pid = child.as_ref().ok().map(Pid::from_child);
            let _ = bear.send(child);
            let Some(pid) = pid else { return };
            // The program stays a zombie after this, so its group cannot be anyone else's.
            let _ = waitid(
                WaitId::Pid(pid),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            );
            let _ = kill_process_group(pid, Signal::KILL);
        });
        let mut child = born.recv().expect("the thread always says")?;
        let mut stdin = child.stdin.take().expect("it is piped");
        let output = child.stdout.take().expect("it is piped");
        let errors = child.stderr.take().expect("it is piped");
        let shared = Arc::new(Shared {
            child: Mutex::new(Some(child)),
            buried: Condvar::new(),
            dismissed: AtomicBool::new(false),
        });

        let (input, messages) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            // A program that is gone does not hear it.
            messages.iter().try_for_each(|line| stdin.write_all(&line))
        });
        let words = thread::spawn(move || last_words(errors));
        let (sender, lines) = mpsc::sync_channel(PENDING);
        thread::spawn({
            let shared = shared.clone();
            move || {
                for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line).into_owned();
                    if sender.send(Said::Line(line)).is_err() {
                        break;
                    }
                }
                let _ = warden.join();
                let status = shared.bury();
                let words = words.join().unwrap_or_default();
                let crash = (!shared.dismissed.load(Ordering::Acquire)).then(|| Crash {
                    code: status.and_then(|status| status.code()),
                    words,
                });
                let _ = sender.send(Said::End(crash));
            }
        });
        let program = Arc::downgrade(&shared);
        leash.cancel.on_cancel(move || {
            if let Some(program) = program.upgrade() {
                program.end();
            }
        });
        let tap = leash.tap.clone();
        let output = Output {
            said: lines,
            tap: tap.clone(),
        };
        Ok((Self { shared, input, tap }, output))
    }

    /// Runs the command on Windows until it ends by itself, is dropped or canceled.
    #[cfg(windows)]
    pub fn start(mut command: Command, leash: &Leash) -> io::Result<(Self, Output)> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn()?;
        let pid = child.id();
        let mut stdin = child.stdin.take().expect("it is piped");
        let output = child.stdout.take().expect("it is piped");
        let errors = child.stderr.take().expect("it is piped");
        let shared = Arc::new(Shared {
            child: Mutex::new(Some(child)),
            pid,
            buried: Condvar::new(),
            dismissed: AtomicBool::new(false),
        });

        let (input, messages) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || messages.iter().try_for_each(|line| stdin.write_all(&line)));
        let words = thread::spawn(move || last_words(errors));
        let (sender, lines) = mpsc::sync_channel(PENDING);
        thread::spawn({
            let shared = shared.clone();
            move || {
                for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line)
                        .trim_end_matches('\r')
                        .to_owned();
                    if sender.send(Said::Line(line)).is_err() {
                        break;
                    }
                }
                let status = shared.bury();
                kill_tree(shared.pid);
                let words = words.join().unwrap_or_default();
                let crash = (!shared.dismissed.load(Ordering::Acquire)).then(|| Crash {
                    code: status.and_then(|status| status.code()),
                    words,
                });
                let _ = sender.send(Said::End(crash));
            }
        });
        let program = Arc::downgrade(&shared);
        leash.cancel.on_cancel(move || {
            if let Some(program) = program.upgrade() {
                program.end();
            }
        });
        let tap = leash.tap.clone();
        let output = Output {
            said: lines,
            tap: tap.clone(),
        };
        Ok((Self { shared, input, tap }, output))
    }

    /// Writes one line of JSON.
    pub fn send(&self, message: &impl Serialize) {
        self.send_secret(message, message);
    }

    /// Writes one line of JSON that holds a secret. Whoever listens in hears `shown` instead.
    pub fn send_secret(&self, message: &impl Serialize, shown: &impl Serialize) {
        self.is_told(shown);
        let mut line = serde_json::to_vec(message).expect("only plain data is sent");
        line.push(b'\n');
        let _ = self.input.send(line);
    }

    /// Takes note of a message that reaches the program another way.
    pub fn is_told(&self, message: &impl Serialize) {
        let text = || serde_json::to_string(message).expect("only plain data is sent");
        self.tap.hear(Speaker::Mia, text);
    }

    /// Asks the program to end, and kills it if that takes too long.
    pub fn end(&self) {
        self.shared.end();
    }
}

impl Shared {
    #[cfg(unix)]
    fn end(self: &Arc<Self>) {
        if self.dismissed.swap(true, Ordering::AcqRel) {
            return;
        }
        signal(&lock(&self.child), Signal::TERM);
        let shared = self.clone();
        thread::spawn(move || {
            let child = lock(&shared.child);
            let waited = shared
                .buried
                .wait_timeout_while(child, GRACE, |child| child.is_some());
            let (child, _) = waited.unwrap_or_else(PoisonError::into_inner);
            signal(&child, Signal::KILL);
        });
    }

    #[cfg(windows)]
    fn end(self: &Arc<Self>) {
        if self.dismissed.swap(true, Ordering::AcqRel) {
            return;
        }
        let pid = self.pid;
        thread::spawn(move || kill_tree(pid));
    }

    /// Takes note of how the program ended, after which its process id can be used again.
    fn bury(&self) -> Option<ExitStatus> {
        let status = lock(&self.child).take()?.wait().ok();
        self.buried.notify_all();
        status
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(unix)]
fn signal(child: &Option<Child>, signal: Signal) {
    if let Some(child) = child {
        let _ = kill_process(Pid::from_child(child), signal);
    }
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

impl Output {
    /// Has the program say these lines, instead of what it writes to its standard output.
    pub fn instead(self, lines: impl Iterator<Item = String> + Send + 'static) -> Self {
        let Self { said: stdout, tap } = self;
        let (end_tx, end_rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            while let Ok(said) = stdout.recv() {
                if let Said::End(crash) = said {
                    let _ = end_tx.send(crash);
                    return;
                }
            }
            let _ = end_tx.send(None);
        });
        let (sender, said) = mpsc::sync_channel(PENDING);
        thread::spawn(move || {
            for line in lines {
                if sender.send(Said::Line(line)).is_err() {
                    return;
                }
            }
            let crash = end_rx.recv().unwrap_or(None);
            let _ = sender.send(Said::End(crash));
        });
        Self { said, tap }
    }

    pub fn next(&self) -> Said {
        self.heard(self.said.recv().unwrap_or(Said::End(None)))
    }

    fn heard(&self, said: Said) -> Said {
        if let Said::Line(line) = &said {
            self.tap.hear(Speaker::Agent, || line.clone());
        }
        said
    }

    /// Has every line read from now on, and tells the reporter in the end that the program is
    /// gone. This does not wait for any of it.
    pub fn follow(self, reporter: Arc<Reporter>, read: impl FnMut(&str) + Send + 'static) {
        self.follow_then(read, move |crash| reporter.exited(crash));
    }

    /// Has every line read from now on, and calls `finish` once the program is gone. This does not
    /// wait for any of it.
    pub fn follow_then(
        self,
        mut read: impl FnMut(&str) + Send + 'static,
        finish: impl FnOnce(Option<Crash>) + Send + 'static,
    ) {
        thread::spawn(move || {
            let crash = loop {
                match self.next() {
                    Said::Line(line) => read(&line),
                    Said::End(crash) => break crash,
                }
            };
            finish(crash);
        });
    }

    /// `None` if nothing was said until then.
    pub fn next_until(&self, end: Instant) -> Option<Said> {
        let limit = end.saturating_duration_since(Instant::now());
        match self.said.recv_timeout(limit) {
            Err(RecvTimeoutError::Timeout) => None,
            said => Some(self.heard(said.unwrap_or(Said::End(None)))),
        }
    }
}

fn last_words(mut errors: impl Read) -> String {
    let mut last = Vec::new();
    let mut chunk = [0; LAST_WORDS];
    while let Ok(length @ 1..) = errors.read(&mut chunk) {
        last.extend_from_slice(&chunk[..length]);
        last.drain(..last.len().saturating_sub(LAST_WORDS));
    }
    String::from_utf8_lossy(&last).trim().to_owned()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn run(script: &str) -> (Program, Output) {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        Program::start(command, &Leash::default()).unwrap()
    }

    fn line(output: &Output) -> String {
        match output.next() {
            Said::Line(line) => line,
            Said::End(crash) => panic!("it ended: {crash:?}"),
        }
    }

    fn end(output: &Output) -> Option<Crash> {
        match output.next() {
            Said::Line(line) => panic!("it said {line:?}"),
            Said::End(crash) => crash,
        }
    }

    #[test]
    fn a_program_is_told_things_and_answers() {
        let (program, output) = run("cat");
        program.send(&["one", "two\nlines"]);
        assert_eq!(line(&output), r#"["one","two\nlines"]"#);
        drop(program);
        assert_eq!(end(&output), None);
    }

    #[test]
    fn a_program_that_ends_by_itself_has_crashed() {
        let (_program, output) = run("echo bye; echo 'no more disk' >&2; exit 3");
        assert_eq!(line(&output), "bye");
        let crash = Crash {
            code: Some(3),
            words: "no more disk".into(),
        };
        assert_eq!(end(&output), Some(crash));
        let (_program, output) = run("kill -9 $$");
        assert_eq!(end(&output), Some(Crash::default()));
    }

    #[test]
    fn nobody_waits_for_a_program_that_does_not_read() {
        let (program, output) = run("echo up; exec sleep 60");
        assert_eq!(line(&output), "up");
        // More than fits into a pipe.
        program.send(&"x".repeat(1 << 20));
        program.send(&"y");
        drop(program);
        assert_eq!(end(&output), None);
    }

    #[test]
    fn a_program_that_will_not_end_is_killed_with_all_it_has_started() {
        let (program, output) = run("trap '' TERM; sleep 60 & echo $!; while :; do sleep 60; done");
        let child = line(&output).parse().unwrap();
        drop(program);
        assert_eq!(end(&output), None);
        let child = Pid::from_raw(child).unwrap();
        // It is gone as soon as whoever adopted it has taken note.
        while rustix::process::test_kill_process(child).is_ok() {
            thread::yield_now();
        }
    }

    #[test]
    fn another_stream_is_heard_to_its_end_without_what_standard_output_says() {
        let mut command = Command::new("sh");
        command.args(["-c", "echo stdout-noise; echo 'boom' >&2; exit 7"]);
        let tap = Tap::open();
        let leash = Leash {
            tap: tap.clone(),
            ..Leash::default()
        };
        let (_program, output) = Program::start(command, &leash).unwrap();
        let lines = (0..2).map(|nth| {
            if nth == 1 {
                thread::sleep(Duration::from_millis(80));
            }
            format!("event-{nth}")
        });
        let output = output.instead(lines);
        assert_eq!(line(&output), "event-0");
        assert_eq!(line(&output), "event-1");
        assert_eq!(
            end(&output),
            Some(Crash {
                code: Some(7),
                words: "boom".into(),
            })
        );
        let heard: Vec<_> = tap.since(0).into_iter().map(|it| it.text).collect();
        assert_eq!(heard, ["event-0", "event-1"]);
    }
}
