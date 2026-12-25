use std::{
    borrow::Cow,
    io::{self, BufWriter, Read as _, Write as _},
    os::unix::process::ExitStatusExt as _,
    path::Path,
    process::{Command, ExitCode, Stdio},
};

use rustix::process::{
    DumpableBehavior, Resource, Rlimit, Signal, getrlimit, set_dumpable_behavior, setrlimit,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use crate::{Error, Fault, Input, Limits, Progress, check, run};

/// The word with which a program is told to [`serve`].
pub const COMMAND: &str = "workflow";

/// How much memory the program may have, with its own code and all that the interpreter needs.
const SPACE: u64 = 1 << 30;

/// How many bytes an answer may have.
const MOST: u64 = 16 << 20;

/// What the program of its own is there for.
#[derive(Serialize, Deserialize)]
enum Order<'a> {
    Run(Cow<'a, Input>),
    Check {
        schema: Cow<'a, Map<String, Value>>,
        result: Cow<'a, Value>,
    },
}

impl Order<'_> {
    /// How long it may keep a processor busy.
    fn seconds(&self) -> u64 {
        match self {
            Self::Run(input) => input.limits.seconds,
            Self::Check { .. } => Limits::default().seconds,
        }
    }
}

/// Does the same as [`run`] in a program of its own, so that no script can do harm to this one.
/// `program` has to call [`serve`] when it is started with [`COMMAND`]. It gets an empty
/// environment.
pub fn run_apart(program: &Path, input: &Input) -> Result<Progress, Error> {
    ask(program, &Order::Run(Cow::Borrowed(input))).unwrap_or_else(|fault| {
        Err(Error {
            position: None,
            fault,
        })
    })
}

/// Does the same as [`check`] in a program of its own, as [`run_apart`] does. If that fails, the
/// result does not have the form either.
pub fn check_apart(
    program: &Path,
    schema: &Map<String, Value>,
    result: &Value,
) -> Result<(), String> {
    let order = Order::Check {
        schema: Cow::Borrowed(schema),
        result: Cow::Borrowed(result),
    };
    ask(program, &order).unwrap_or_else(|fault| Err(fault.to_string()))
}

/// What the program answers to an order.
fn ask<T: DeserializeOwned>(program: &Path, order: &Order) -> Result<T, Fault> {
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
    let _ = serde_json::to_writer(BufWriter::new(stdin), order);
    let mut answer = Vec::new();
    let heard = stdout.take(MOST + 1).read_to_end(&mut answer);
    let status = child.wait().map_err(broken)?;
    heard.map_err(broken)?;
    if answer.len() as u64 > MOST {
        return Err(Fault::Broken(format!("more than {MOST} bytes to say")));
    }
    if status.signal() == Some(Signal::XCPU.as_raw()) {
        return Err(Fault::TooLong(order.seconds()));
    }
    if !status.success() {
        return Err(Fault::Broken(status.to_string()));
    }
    serde_json::from_slice(&answer).map_err(|error| Fault::Broken(error.to_string()))
}

/// What the program of its own does for [`run_apart`] and [`check_apart`]: it reads an order, and
/// writes what comes of it.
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
    let order: Order = serde_json::from_str(&io::read_to_string(io::stdin())?)?;
    // Its end is told to whoever asked. The system need not keep a record or tell the user.
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    limit(Resource::As, SPACE, SPACE)?;
    // The first of the two ends it with a signal that says why.
    limit(Resource::Cpu, order.seconds(), order.seconds() + 1)?;
    let mut stdout = io::stdout().lock();
    match order {
        Order::Run(input) => serde_json::to_writer(&mut stdout, &run(&input)),
        Order::Check { schema, result } => {
            serde_json::to_writer(&mut stdout, &check(&schema, &result))
        }
    }?;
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
