//! Runs what the user has written for the shell, for an agent whose own interface does that by
//! itself, beside the agent.

use std::{
    io::{self, BufRead as _, BufReader, PipeReader, Read as _},
    mem,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver},
    },
    thread,
    time::Duration,
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{Cancel, Entry, InquiryId, Outcome, Response, Signal, ToolEnd, Update};
use uuid::Uuid;

use crate::{Author, Connection, Input, Settings, reporter::Reporter};

/// How many bytes of each of its two outputs are kept.
const LIMIT: u64 = 30_000;

/// How long it may take to read the last of what a command has printed. Something that it has left
/// in the background can hold on to its output for as long as it likes.
const LAST_WORDS: Duration = Duration::from_millis(300);

/// Makes the command that has a shell run this line.
pub type Shell = Box<dyn Fn(&str) -> Command + Send + Sync>;

/// What the agent hears of a line that was run and what that has printed, if it hears of it.
type Tell = fn(&str, &Printed) -> Option<String>;

/// An agent together with a shell for the user. While a command runs, the agent gets nothing else.
pub struct WithShell<C: Connection> {
    agent: Arc<C>,
    reporter: Arc<Reporter>,
    shell: Shell,
    tell: Tell,
    running: Arc<Mutex<Option<Running>>>,
}

struct Running {
    cancel: Cancel,
    /// What the agent gets afterwards.
    waiting: Vec<Input>,
}

#[derive(Clone, Default)]
pub struct Printed {
    /// Both, line by line as they came.
    all: String,
    pub output: String,
    pub errors: String,
}

impl<C: Connection + 'static> WithShell<C> {
    pub fn new(agent: C, reporter: Arc<Reporter>, shell: Shell, tell: Tell) -> Self {
        Self {
            agent: Arc::new(agent),
            reporter,
            shell,
            tell,
            running: Arc::default(),
        }
    }

    fn run(&self, input: &Input, cancel: Cancel) {
        let (line, command) = (input.text.clone(), (self.shell)(&input.text));
        let call = self.reporter.runs(input.id, &line);
        // Not held on to, because dropping it is what ends the agent.
        let agent = Arc::downgrade(&self.agent);
        let (reporter, running, tell) = (self.reporter.clone(), self.running.clone(), self.tell);
        thread::spawn(move || {
            let (end, printed) = run(command, &cancel, {
                let (reporter, id) = (reporter.clone(), call.id.clone());
                move |more| reporter.printed(&id, more)
            });
            let output = printed.all.clone();
            reporter.tell(Update::Entry(Entry::Tool { call, end, output }));
            let mut running = lock(&running);
            let waiting = running.take().map_or_else(Vec::new, |it| it.waiting);
            let Some(agent) = agent.upgrade() else { return };
            match end {
                ToolEnd::Canceled => {
                    reporter.tell(Update::Signal(Signal::Ended(Outcome::Interrupted)));
                }
                _ => match tell(&line, &printed) {
                    Some(told) => {
                        let id = Uuid::new_v4().into();
                        agent.send(Input::new(id, told, Author::User));
                    }
                    None => reporter.tell(Update::Signal(Signal::Ended(Outcome::Completed))),
                },
            }
            waiting.into_iter().for_each(|input| agent.send(input));
        });
    }
}

impl<C: Connection + 'static> Connection for WithShell<C> {
    fn send(&self, input: Input) {
        let mut running = lock(&self.running);
        if let Some(running) = &mut *running {
            running.waiting.push(input);
        } else if input.for_shell {
            let cancel = Cancel::new();
            *running = Some(Running {
                cancel: cancel.clone(),
                waiting: Vec::new(),
            });
            self.run(&input, cancel);
        } else {
            self.agent.send(input);
        }
    }

    fn interrupt(&self) {
        match &mut *lock(&self.running) {
            Some(running) => {
                running.waiting.clear();
                running.cancel.cancel();
            }
            None => self.agent.interrupt(),
        }
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        self.agent.answer(inquiry, response);
    }

    fn change(&self, settings: Settings) {
        self.agent.change(settings);
    }

    fn hook(&self, input: HookInput, responder: Responder<HookOutput>) {
        self.agent.hook(input, responder);
    }

    fn marks_own_tools(&self) -> bool {
        self.agent.marks_own_tools()
    }
}

impl<C: Connection> Drop for WithShell<C> {
    fn drop(&mut self) {
        if let Some(running) = &*lock(&self.running) {
            running.cancel.cancel();
        }
    }
}

/// Where the text from one of the two pipes of a command belongs.
type Part = fn(&mut Printed) -> &mut String;

/// Runs a command to its end, or until it is canceled. Shows what it prints while it does.
fn run(
    mut command: Command,
    cancel: &Cancel,
    show: impl Fn(&str) + Clone + Send + 'static,
) -> (ToolEnd, Printed) {
    let printed = Arc::new(Mutex::new(Printed::default()));
    let ran = (|| {
        let (output, for_output) = io::pipe()?;
        let (errors, for_errors) = io::pipe()?;
        let parts: [(_, Part); 2] = [
            (output, |printed| &mut printed.output),
            (errors, |printed| &mut printed.errors),
        ];
        let read = parts.map(|(pipe, part)| {
            let (printed, show) = (printed.clone(), show.clone());
            read(pipe, move |line| {
                let mut printed = lock(&printed);
                *part(&mut printed) += line;
                printed.all += line;
                show(line);
            })
        });
        command
            .stdin(Stdio::null())
            .stdout(for_output)
            .stderr(for_errors);
        let status = mia_program::run(&mut command, cancel);
        // It has the other ends of the pipes.
        drop(command);
        for is_read in read {
            let _ = is_read.recv_timeout(LAST_WORDS);
        }
        status
    })();
    let mut printed = mem::take(&mut *lock(&printed));
    let end = match ran {
        Ok(Some(status)) if status.success() => ToolEnd::Succeeded,
        Ok(Some(_)) => ToolEnd::Failed,
        Ok(None) => ToolEnd::Canceled,
        Err(error) => {
            let error = error.to_string();
            printed.all += &error;
            printed.errors += &error;
            ToolEnd::Failed
        }
    };
    (end, printed)
}

/// Passes on what comes out of a pipe, line by line, as far as it is kept. The receiver learns when
/// nothing more will come.
fn read(pipe: PipeReader, mut hear: impl FnMut(&str) + Send + 'static) -> Receiver<()> {
    let (sender, is_read) = mpsc::channel();
    thread::spawn(move || {
        let _at_the_end = sender;
        let mut pipe = BufReader::new(pipe);
        let lines = pipe.by_ref().take(LIMIT).split(b'\n');
        for line in lines.map_while(Result::ok) {
            hear(&(String::from_utf8_lossy(&line) + "\n"));
        }
        // If nobody read the rest, the command could not go on.
        if io::copy(&mut pipe, &mut io::sink()).is_ok_and(|rest| rest > 0) {
            hear("…\n");
        }
    });
    is_read
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Instant;

    use super::*;

    fn sh(line: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", line]);
        command
    }

    #[test]
    fn both_outputs_are_kept_apart_and_shown_together() {
        let shown = Arc::new(Mutex::new(String::new()));
        let (end, printed) = run(
            sh("echo one; sleep 0.1; printf two >&2; exit 3"),
            &Cancel::new(),
            {
                let shown = shown.clone();
                move |more| *lock(&shown) += more
            },
        );
        assert_eq!(end, ToolEnd::Failed);
        assert_eq!((&*printed.output, &*printed.errors), ("one\n", "two\n"));
        assert_eq!(printed.all, "one\ntwo\n");
        assert_eq!(*lock(&shown), printed.all);
    }

    #[test]
    fn what_prints_without_end_is_cut_and_can_go_on() {
        let (end, printed) = run(sh("yes | head -c 1000000"), &Cancel::new(), |_| {});
        assert_eq!(end, ToolEnd::Succeeded);
        assert!(printed.output.starts_with("y\ny\n"));
        assert!(printed.output.ends_with("y\n…\n"));
        assert!(printed.output.len() < 31_000, "{}", printed.output.len());
    }

    #[test]
    fn nobody_waits_for_what_is_left_in_the_background() {
        let begun = Instant::now();
        let (end, printed) = run(sh("sleep 20 & echo begun"), &Cancel::new(), |_| {});
        assert_eq!((end, &*printed.all), (ToolEnd::Succeeded, "begun\n"));
        assert!(begun.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_command_is_stopped_with_all_it_has_started() {
        let cancel = Cancel::new();
        let stop = cancel.clone();
        let (end, printed) = run(sh("echo begun; sleep 20 | cat"), &cancel, move |_| {
            stop.cancel()
        });
        assert_eq!((end, &*printed.all), (ToolEnd::Canceled, "begun\n"));
    }

    #[test]
    fn what_cannot_be_run_says_why() {
        let (end, printed) = run(Command::new("/no/such/shell"), &Cancel::new(), |_| {});
        assert_eq!(end, ToolEnd::Failed);
        assert!(
            printed.errors.contains("No such file"),
            "{}",
            printed.errors
        );
    }
}
