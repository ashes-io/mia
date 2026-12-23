//! Runs the user's programs so that they can be canceled and never wait for a terminal.

use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read as _, Seek as _, Write as _},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use mia_domain::Cancel;

use crate::Error;

/// How much of what a failed program said is kept. The end says why it failed.
const SAID: usize = 16 * 1024;

/// The user's programs, in the environment they are used to.
#[derive(Clone)]
pub(crate) struct Programs {
    environment: Arc<[(OsString, OsString)]>,
    cancel: Cancel,
}

impl Programs {
    pub fn new(
        environment: impl IntoIterator<Item = (OsString, OsString)>,
        cancel: Cancel,
    ) -> Self {
        Self {
            environment: environment.into_iter().collect(),
            cancel,
        }
    }

    /// The same programs for work that has to be done even after the user canceled.
    pub fn uncancelable(&self) -> Self {
        Self {
            environment: self.environment.clone(),
            cancel: Cancel::default(),
        }
    }

    pub fn call(&self, program: &'static str, folder: &Path) -> Call {
        let mut command = Command::new(program);
        command
            .current_dir(folder)
            .env_clear()
            .envs(self.environment.iter().map(|(name, value)| (name, value)));
        Call {
            cancel: self.cancel.clone(),
            program,
            folder: folder.into(),
            command,
            settings: 0,
            input: Vec::new(),
        }
    }
}

/// One run of a program, before it starts.
pub(crate) struct Call {
    cancel: Cancel,
    program: &'static str,
    folder: PathBuf,
    command: Command,
    settings: usize,
    input: Vec<u8>,
}

impl Call {
    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.command.arg(arg);
        self
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Self {
        self.command.args(args);
        self
    }

    pub fn env(mut self, name: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.command.env(name, value);
        self
    }

    /// Overrides a setting of git, also for a git that the program itself runs.
    pub fn set(self, name: &str, value: &str) -> Self {
        let number = self.settings;
        let mut call = self
            .env(format!("GIT_CONFIG_KEY_{number}"), name)
            .env(format!("GIT_CONFIG_VALUE_{number}"), value)
            .env("GIT_CONFIG_COUNT", (number + 1).to_string());
        call.settings += 1;
        call
    }

    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = input.into();
        self
    }

    /// Runs the program and returns its output. Anything but success is an error.
    pub fn output(self) -> Result<Vec<u8>, Error> {
        let done = self.run()?;
        if done.code == Some(0) {
            Ok(done.output)
        } else {
            Err(done.failure())
        }
    }

    /// Runs a program that answers yes with exit code 0 and no with 1.
    pub fn answer(self) -> Result<(bool, Vec<u8>), Error> {
        let done = self.run()?;
        match done.code {
            Some(0) => Ok((true, done.output)),
            Some(1) => Ok((false, done.output)),
            _ => Err(done.failure()),
        }
    }

    pub fn run(mut self) -> Result<Done, Error> {
        // Files instead of pipes: a program that stays behind in the background may hold on to
        // them for as long as it likes.
        let mut input = tempfile::tempfile()?;
        input.write_all(&self.input)?;
        input.rewind()?;
        let (output, errors) = (tempfile::tempfile()?, tempfile::tempfile()?);
        self.command
            .stdin(input)
            .stdout(output.try_clone()?)
            .stderr(errors.try_clone()?);
        let status = mia_program::run(&mut self.command, &self.cancel);
        let status = status.map_err(|error| {
            if error.kind() != io::ErrorKind::NotFound {
                Error::Io(error)
            } else if self.folder.is_dir() {
                Error::NotInstalled(self.program)
            } else {
                Error::NoFolder(self.folder)
            }
        })?;
        let status = status.ok_or(Error::Canceled)?;
        let name = self.command.get_args().take(2);
        let name = name.take_while(|arg| !arg.as_encoded_bytes().starts_with(b"-"));
        Ok(Done {
            command: name.fold(self.program.into(), |command, arg| {
                format!("{command} {}", arg.display())
            }),
            code: status.code(),
            output: read(output)?,
            errors: read(errors)?,
        })
    }
}

fn read(mut file: File) -> io::Result<Vec<u8>> {
    let mut content = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut content)?;
    Ok(content)
}

pub(crate) struct Done {
    command: String,
    /// `None` if a signal ended the program.
    pub code: Option<i32>,
    pub output: Vec<u8>,
    errors: Vec<u8>,
}

impl Done {
    /// The error with what the program said about it.
    pub fn failure(self) -> Error {
        let said = [self.errors, self.output]
            .into_iter()
            .map(|said| said.trim_ascii().to_vec())
            .find(|said| !said.is_empty())
            .unwrap_or_default();
        let end = &said[said.len().saturating_sub(SAID)..];
        Error::Failed {
            command: self.command,
            said: String::from_utf8_lossy(end).into_owned(),
        }
    }
}
