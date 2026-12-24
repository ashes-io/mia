use std::{
    io::{self, BufWriter, Read as _, Write as _},
    os::unix::process::ExitStatusExt as _,
    path::Path,
    process::{Command, ExitCode, Stdio},
};

use rustix::process::{
    DumpableBehavior, Resource, Rlimit, Signal, getrlimit, set_dumpable_behavior, setrlimit,
};

use crate::{Error, Fault, Input, Progress, run};

/// The word with which a program is told to [`serve`].
pub const COMMAND: &str = "workflow";

/// How much memory the program may have, with its own code and all that the interpreter needs.
const SPACE: u64 = 1 << 30;

/// How many bytes an answer may have.
const MOST: u64 = 16 << 20;

/// Does the same as [`run`] in a program of its own, so that no script can do harm to this one.
/// `program` has to call [`serve`] when it is started with [`COMMAND`]. It gets an empty
/// environment.
pub fn run_apart(program: &Path, input: &Input) -> Result<Progress, Error> {
    ask(program, input).unwrap_or_else(|fault| {
        Err(Error {
            position: None,
            fault,
        })
    })
}

fn ask(program: &Path, input: &Input) -> Result<Result<Progress, Error>, Fault> {
    let broken = |error: io::Error| Fault::Broken(error.to_string());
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
        return Err(Fault::Broken(format!("more than {MOST} bytes to say")));
    }
    if status.signal() == Some(Signal::XCPU.as_raw()) {
        return Err(Fault::TooLong(input.limits.seconds));
    }
    if !status.success() {
        return Err(Fault::Broken(status.to_string()));
    }
    serde_json::from_slice(&answer).map_err(|error| Fault::Broken(error.to_string()))
}

/// What the program of its own does: it reads an [`Input`], and writes how far the script comes.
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
    // Its end is told to whoever asked. The system need not keep a record or tell the user.
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    limit(Resource::As, SPACE, SPACE)?;
    // The first of the two ends it with a signal that says why.
    limit(
        Resource::Cpu,
        input.limits.seconds,
        input.limits.seconds + 1,
    )?;
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &run(&input))?;
    stdout.flush()
}

fn limit(resource: Resource, current: u64, maximum: u64) -> io::Result<()> {
    // Nobody can go beyond what somebody else has set.
    let highest = getrlimit(resource).maximum.unwrap_or(u64::MAX);
    let limits = Rlimit {
        current: Some(current.min(highest)),
        maximum: Some(maximum.min(highest)),
    };
    Ok(setrlimit(resource, limits)?)
}
