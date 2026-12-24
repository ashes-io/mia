use std::{path::PathBuf, process::Command};

/// One mia: where it keeps its things, and how it is started.
#[derive(Clone, Debug)]
pub struct Mia {
    /// mia's own program.
    pub program: PathBuf,
    /// Where it keeps what lasts.
    pub data: PathBuf,
    /// Where it keeps what is gone when the system has started again.
    pub run: PathBuf,
    /// The data is where the user has said, and not in the usual place.
    pub is_apart: bool,
    /// Other programs of the user may see and use its window.
    pub is_debugged: bool,
}

impl Mia {
    /// Starts the program as the same mia.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        if self.is_apart {
            command.arg("--data").arg(&self.data);
        }
        if self.is_debugged {
            command.arg("--debug");
        }
        command
    }
}
