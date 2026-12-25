//! Runs the scripts of workflows for the tests of the engine, as mia does for the engine itself.

use std::process::ExitCode;

fn main() -> ExitCode {
    mia_workflow::serve()
}
