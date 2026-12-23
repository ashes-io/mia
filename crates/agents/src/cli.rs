use std::{
    env, fmt,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::Profile;

/// The user's installation of an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cli {
    pub program: PathBuf,
    pub version: Version,
    /// Variables it needs beside those of mia's own environment.
    pub environment: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CliError {
    #[error("{0} is not installed")]
    Missing(String),
    #[error("{} does not run: {reason}", program.display())]
    Broken { program: PathBuf, reason: String },
    #[error("{} has version {found}, but mia needs {needed}", program.display())]
    TooOld {
        program: PathBuf,
        found: Version,
        needed: Version,
    },
}

impl Cli {
    /// Finds the program of an agent and makes sure that it runs and is new enough.
    ///
    /// Without a `path` from the user it is looked up in `PATH`. A desktop session's `PATH` can
    /// lack folders that the user's shell adds.
    pub fn find(
        agent: &Profile,
        path: Option<&Path>,
        environment: Vec<(String, String)>,
    ) -> Result<Self, CliError> {
        let program = match path {
            Some(path) => is_program(path).then(|| path.to_owned()),
            None => look_up(&agent.program),
        };
        let missing = || {
            let name = path.map(|path| path.display().to_string());
            CliError::Missing(name.unwrap_or_else(|| agent.program.clone()))
        };
        let program = program.ok_or_else(missing)?;
        let found = ask_version(&program, &environment).map_err(|reason| CliError::Broken {
            program: program.clone(),
            reason,
        })?;
        if found < agent.needs {
            return Err(CliError::TooOld {
                program,
                found,
                needed: agent.needs,
            });
        }
        Ok(Self {
            program,
            version: found,
            environment,
        })
    }

    /// The program in this folder, to be started on a terminal.
    pub(crate) fn terminal_command(&self, folder: &Path) -> mia_terminal::Command {
        let program = self.program.to_string_lossy();
        let command = mia_terminal::Command::new(program).directory(folder);
        let variables = self.environment.iter();
        variables.fold(command, |command, (name, value)| command.env(name, value))
    }

    /// The program in this folder, with nothing on its standard input and output yet.
    pub(crate) fn command(&self, folder: &Path) -> Command {
        let mut command = Command::new(&self.program);
        command
            .current_dir(folder)
            .envs(self.environment.iter().cloned());
        command
    }
}

fn look_up(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|path| is_program(path))
}

fn is_program(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

fn ask_version(program: &Path, environment: &[(String, String)]) -> Result<Version, String> {
    let output = Command::new(program)
        .arg("--version")
        .envs(environment.iter().cloned())
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    let said = |stream: &[u8]| String::from_utf8_lossy(stream).trim().to_owned();
    if !output.status.success() {
        return Err(format!("{} {}", output.status, said(&output.stderr)));
    }
    let answer = said(&output.stdout);
    let version = answer.split_whitespace().find_map(Version::parse);
    version.ok_or_else(|| format!("it says that its version is {answer:?}"))
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim_start_matches('v').splitn(3, '.');
        let mut next = || {
            let part = parts.next()?;
            // A pre-release such as `3-beta.1` counts as the release it leads to.
            part.split(['-', '+']).next()?.parse().ok()
        };
        Some(Self(next()?, next()?, next()?))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.0, self.1, self.2)
    }
}
