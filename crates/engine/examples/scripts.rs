//! Runs the scripts of workflows and starts custom agents for the tests of the engine, as mia does
//! for the engine itself.

use std::{env, os::unix::process::CommandExt as _, process::Command, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "keep") {
        let error = Command::new(&args[1]).args(&args[2..]).exec();
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    mia_workflow::serve()
}
