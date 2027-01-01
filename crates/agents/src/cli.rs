#[cfg(any(windows, test))]
use std::ffi::OsStr;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use mia_domain::{Profile, Version};

use crate::{Setup, shell::Shell};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
    #[error("{} has version {found}, but Mia needs {needed}", program.display())]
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
        #[cfg(unix)]
        let program = match path {
            Some(path) => is_program(path).then(|| path.to_owned()),
            None => look_up(&agent.program),
        };
        #[cfg(windows)]
        let program = match path {
            Some(path) => resolve_program(path),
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
    #[cfg(unix)]
    pub(crate) fn session_command(&self, setup: &Setup) -> Command {
        let mut command = Command::new(&setup.mia.program);
        command.arg("keep").arg(&self.program);
        let mut command = self.prepare(command, setup.folder.path());
        command.envs(setup.mia.access.clone());
        command
    }

    #[cfg(windows)]
    pub(crate) fn session_command(&self, setup: &Setup) -> Command {
        let mut command = self.prepare(Command::new(&self.program), setup.folder.path());
        command.envs(setup.mia.access.clone());
        command
    }

    /// Has the user's shell run a line where the session works, much as the agent's own interface
    /// does. That ends with mia, even if mia is killed.
    #[cfg(unix)]
    pub(crate) fn shell(&self, setup: &Setup) -> Shell {
        let (cli, folder) = (self.clone(), setup.folder.path().to_owned());
        let keeper = setup.mia.program.clone();
        Box::new(move |line| {
            let shell = env::var_os("SHELL").filter(|shell| !shell.is_empty());
            let mut command = Command::new(&keeper);
            command
                .arg("keep")
                .arg(shell.unwrap_or_else(|| "/bin/sh".into()))
                .args(["-c", line]);
            cli.prepare(command, &folder)
        })
    }

    #[cfg(windows)]
    pub(crate) fn shell(&self, setup: &Setup) -> Shell {
        let (cli, folder) = (self.clone(), setup.folder.path().to_owned());
        Box::new(move |line| {
            let shell = env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
            let mut command = Command::new(shell);
            // It takes everything between the first quote and the last one as it is.
            command
                .args(["/D", "/S", "/C"])
                .raw_arg(format!("\"{line}\""));
            cli.prepare(command, &folder)
        })
    }

    fn prepare(&self, mut command: Command, folder: &Path) -> Command {
        command
            .current_dir(folder)
            .envs(self.environment.iter().cloned());
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
}

#[cfg(unix)]
fn look_up(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|path| is_program(path))
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
fn look_up(name: &str) -> Option<PathBuf> {
    let pathext = env::var_os("PATHEXT").unwrap_or_default();
    env::split_paths(&env::var_os("PATH")?)
        .find_map(|folder| resolve_windows_program(&folder.join(name), &pathext))
}

#[cfg(windows)]
fn resolve_program(path: &Path) -> Option<PathBuf> {
    let pathext = env::var_os("PATHEXT").unwrap_or_default();
    resolve_windows_program(path, &pathext)
}

#[cfg(any(windows, test))]
fn resolve_windows_program(candidate: &Path, pathext: &OsStr) -> Option<PathBuf> {
    let raw = pathext.to_string_lossy();
    let raw = if raw.trim().is_empty() {
        ".COM;.EXE;.BAT;.CMD"
    } else {
        raw.as_ref()
    };
    let exts: Vec<String> = raw
        .split(';')
        .map(str::trim)
        .filter(|ext| !ext.is_empty())
        .map(|ext| {
            if ext.starts_with('.') {
                ext.to_ascii_lowercase()
            } else {
                format!(".{}", ext.to_ascii_lowercase())
            }
        })
        .collect();

    if let Some(ext) = candidate.extension().and_then(OsStr::to_str) {
        let dotted = format!(".{}", ext.to_ascii_lowercase());
        if exts.contains(&dotted) && candidate.is_file() {
            return Some(candidate.to_owned());
        }
    }
    let base = candidate.as_os_str();
    for ext in &exts {
        let mut with_ext = base.to_os_string();
        with_ext.push(ext);
        let path = PathBuf::from(with_ext);
        if path.is_file() {
            return Some(path);
        }
    }
    None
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
    let mut command = Command::new(program);
    command
        .arg("--version")
        .envs(environment.iter().cloned())
        .stdin(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    let output = command.output().map_err(|error| error.to_string())?;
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn windows_program_lookup_resolves_pathext_and_rejects_non_executables() {
        let dir = tempfile::tempdir().unwrap();
        let pathext = OsStr::new(".EXE;.CMD;.BAT");
        let claude_cmd = dir.path().join("claude.cmd");
        let opencode_exe = dir.path().join("opencode.exe");
        let readme = dir.path().join("Cargo.toml");
        fs::write(&claude_cmd, b"@echo off\r\n").unwrap();
        fs::write(&opencode_exe, b"mz").unwrap();
        fs::write(&readme, b"[package]\n").unwrap();

        assert_eq!(
            resolve_windows_program(&dir.path().join("claude"), pathext),
            Some(claude_cmd.clone())
        );
        assert_eq!(
            resolve_windows_program(&claude_cmd, pathext),
            Some(claude_cmd)
        );
        assert_eq!(
            resolve_windows_program(&dir.path().join("opencode"), pathext),
            Some(opencode_exe)
        );
        assert_eq!(resolve_windows_program(&readme, pathext), None);
    }
}
