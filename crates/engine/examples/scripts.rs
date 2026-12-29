//! Runs the scripts of workflows and starts custom agents for the tests of the engine, as mia does
//! for the engine itself.

#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::{env, process::Command, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "keep") {
        #[cfg(unix)]
        {
            let error = Command::new(&args[1]).args(&args[2..]).exec();
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
        #[cfg(windows)]
        {
            return match Command::new(&args[1]).args(&args[2..]).status() {
                Ok(status) => status
                    .code()
                    .and_then(|code| u8::try_from(code).ok())
                    .map_or(ExitCode::FAILURE, ExitCode::from),
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            };
        }
    }
    mia_workflow::serve()
}
