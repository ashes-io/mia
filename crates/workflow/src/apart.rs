#[cfg(unix)]
use std::os::unix::process::ExitStatusExt as _;
use std::{
    io::{self, BufWriter, Read as _, Write as _},
    path::Path,
    process::{Command, ExitCode, Stdio},
};

#[cfg(unix)]
use rustix::process::{
    DumpableBehavior, Resource, Rlimit, Signal, getrlimit, set_dumpable_behavior, setrlimit,
};
use serde::de::DeserializeOwned;

use crate::{Input, Progress, ScriptError, ScriptFault, run};

/// The word with which a program is told to [`serve`].
pub const COMMAND: &str = "workflow";

/// How much memory the program may have, with its own code and all that the interpreter needs.
#[cfg(unix)]
const SPACE: u64 = 1 << 30;

/// How many bytes an answer may have.
const MOST: u64 = 16 << 20;

/// Does the same as [`run`] in a program of its own, so that no script can do harm to this one.
/// `program` has to call [`serve`] when it is started with [`COMMAND`]. It gets an empty
/// environment.
pub fn run_apart(program: &Path, input: &Input) -> Result<Progress, ScriptError> {
    ask(program, input).unwrap_or_else(|fault| {
        Err(ScriptError {
            position: None,
            fault,
        })
    })
}

/// What the program answers for a script run.
#[cfg(unix)]
fn ask<T: DeserializeOwned>(program: &Path, input: &Input) -> Result<T, ScriptFault> {
    let broken = |error: io::Error| ScriptFault::Broken(error.to_string());
    let mut child = Command::new(program)
        .arg(COMMAND)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(broken)?;
    let stdin = child.stdin.take().expect("it was asked for");
    let stdout = child.stdout.take().expect("it was asked for");
    // It answers once it has read everything. If it does not get that far, its end says why.
    let _ = serde_json::to_writer(BufWriter::new(stdin), input);
    let mut answer = Vec::new();
    let heard = stdout.take(MOST + 1).read_to_end(&mut answer);
    let status = child.wait().map_err(broken)?;
    heard.map_err(broken)?;
    if answer.len() as u64 > MOST {
        return Err(ScriptFault::Broken(format!(
            "more than {MOST} bytes to say"
        )));
    }
    if status.signal() == Some(Signal::XCPU.as_raw()) {
        return Err(ScriptFault::TooLong(input.limits.seconds));
    }
    if !status.success() {
        return Err(ScriptFault::Broken(status.to_string()));
    }
    serde_json::from_slice(&answer).map_err(|error| ScriptFault::Broken(error.to_string()))
}

/// What the program answers for a script run.
#[cfg(windows)]
fn ask<T: DeserializeOwned>(program: &Path, input: &Input) -> Result<T, ScriptFault> {
    use std::{
        env,
        os::windows::process::CommandExt as _,
        sync::{
            Arc, Mutex, PoisonError,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
        time::Duration,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let broken = |error: io::Error| ScriptFault::Broken(error.to_string());
    let mut command = Command::new(program);
    command
        .arg(COMMAND)
        .creation_flags(CREATE_NO_WINDOW)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    for name in ["SystemRoot", "TEMP"] {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
    let mut child = command.spawn().map_err(broken)?;
    let stdin = child.stdin.take().expect("it was asked for");
    let stdout = child.stdout.take().expect("it was asked for");

    let child = Arc::new(Mutex::new(child));
    let timed_out = Arc::new(AtomicBool::new(false));
    let (done, cancel_watchdog) = mpsc::channel();
    let limit = Duration::from_secs(input.limits.seconds);
    let watchdog = thread::spawn({
        let child = child.clone();
        let timed_out = timed_out.clone();
        move || {
            if cancel_watchdog.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
                if matches!(child.try_wait(), Ok(None)) {
                    timed_out.store(true, Ordering::Release);
                    let _ = child.kill();
                }
            }
        }
    });

    // It answers once it has read everything. If it does not get that far, its end says why.
    let _ = serde_json::to_writer(BufWriter::new(stdin), input);
    let mut answer = Vec::new();
    let heard = stdout.take(MOST + 1).read_to_end(&mut answer);
    let _ = done.send(());
    let _ = watchdog.join();
    let status = child
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .wait()
        .map_err(broken)?;
    if timed_out.load(Ordering::Acquire) {
        return Err(ScriptFault::TooLong(input.limits.seconds));
    }
    heard.map_err(broken)?;
    if answer.len() as u64 > MOST {
        return Err(ScriptFault::Broken(format!(
            "more than {MOST} bytes to say"
        )));
    }
    if !status.success() {
        return Err(ScriptFault::Broken(status.to_string()));
    }
    serde_json::from_slice(&answer).map_err(|error| ScriptFault::Broken(error.to_string()))
}

/// What the program of its own does for [`run_apart`]: it reads [`Input`], and writes what comes
/// of [`run`].
pub fn serve() -> ExitCode {
    match answer() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{COMMAND}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn answer() -> io::Result<()> {
    let input: Input = serde_json::from_str(&io::read_to_string(io::stdin())?)?;
    #[cfg(unix)]
    {
        // Its end is told to whoever asked. The system need not keep a record or tell the user.
        set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
        limit(Resource::As, SPACE, SPACE)?;
        // The first of the two ends it with a signal that says why.
        let seconds = input.limits.seconds;
        limit(Resource::Cpu, seconds, seconds + 1)?;
    }
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &run(&input))?;
    stdout.flush()
}

#[cfg(unix)]
fn limit(resource: Resource, current: u64, maximum: u64) -> io::Result<()> {
    // Nobody can go beyond what somebody else has set.
    let highest = getrlimit(resource).maximum.unwrap_or(u64::MAX);
    let limits = Rlimit {
        current: Some(current.min(highest)),
        maximum: Some(maximum.min(highest)),
    };
    Ok(setrlimit(resource, limits)?)
}
