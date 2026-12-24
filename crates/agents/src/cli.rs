use std::{
    env,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use mia_domain::{Profile, Version};

use crate::Setup;

/// The user's installation of an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cli {
    pub program: PathBuf,
    /// `None` if mia did not ask for it.
    pub version: Option<Version>,
    /// Variables it needs beside those of mia's own environment.
    pub environment: Vec<(String, String)>,
}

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
        let version = match agent.needs {
            Some(needed) => Some(check_version(&program, &environment, needed)?),
            None => None,
        };
        Ok(Self {
            program,
            version,
            environment,
        })
    }

    /// The program in this folder, to be started on a terminal.
    pub(crate) fn terminal_command(&self, folder: &Path) -> mia_terminal::Command {
        mia_terminal::Command::new(self.program.to_string_lossy())
            .directory(folder)
            .envs(self.environment.iter().cloned())
    }

    /// The program in this folder, to be asked something and then to end.
    pub(crate) fn command(&self, folder: &Path) -> Command {
        self.prepare(Command::new(&self.program), folder)
    }

    /// The program for a session. It ends with mia, even if that is killed.
    pub(crate) fn session_command(&self, setup: &Setup) -> Command {
        let mut command = Command::new(&setup.mia.program);
        command.arg("keep").arg(&self.program);
        let mut command = self.prepare(command, setup.folder.path());
        command.envs(setup.mia.access.clone());
        command
    }

    fn prepare(&self, mut command: Command, folder: &Path) -> Command {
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

fn check_version(
    program: &Path,
    environment: &[(String, String)],
    needed: Version,
) -> Result<Version, CliError> {
    let program = program.to_owned();
    match ask_version(&program, environment) {
        Ok(found) if found < needed => Err(CliError::TooOld {
            program,
            found,
            needed,
        }),
        Ok(found) => Ok(found),
        Err(reason) => Err(CliError::Broken { program, reason }),
    }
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
    let version = answer.split_whitespace().find_map(parse_version);
    version.ok_or_else(|| format!("it says that its version is {answer:?}"))
}

fn parse_version(text: &str) -> Option<Version> {
    let mut parts = text.trim_start_matches('v').splitn(3, '.');
    let mut next = || {
        let part = parts.next()?;
        // A pre-release such as `3-beta.1` counts as the release it leads to.
        part.split(['-', '+']).next()?.parse().ok()
    };
    Some(Version(next()?, next()?, next()?))
}
