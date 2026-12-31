#[cfg(unix)]
use std::{
    ffi::OsStr,
    os::unix::ffi::{OsStrExt as _, OsStringExt as _},
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use mia_domain::{Cancel, CommitId, Worktree};

use crate::{
    Error,
    program::{Call, Programs},
};

/// The oldest version with everything that is used here.
const OLDEST: (u32, u32) = (2, 38);

/// With these variables a user says who they are and how to reach a server. All others that
/// start with `GIT_` would change what git works on or what it prints.
const KEPT: [&str; 14] = [
    "GIT_ASKPASS",
    "GIT_AUTHOR_EMAIL",
    "GIT_AUTHOR_NAME",
    "GIT_COMMITTER_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_CONFIG_SYSTEM",
    "GIT_PROXY_COMMAND",
    "GIT_SSH",
    "GIT_SSH_COMMAND",
    "GIT_SSH_VARIANT",
    "GIT_SSL_CAINFO",
    "GIT_SSL_CAPATH",
];

/// These would change whom `gh` asks and what it prints.
const DROPPED: [&str; 4] = ["CLICOLOR_FORCE", "GH_DEBUG", "GH_FORCE_TTY", "GH_REPO"];

/// Everything that can fire in what mia does, other than pushing.
const SILENCED: [&str; 10] = [
    "commit-msg",
    "post-checkout",
    "post-commit",
    "post-index-change",
    "post-merge",
    "pre-auto-gc",
    "pre-commit",
    "pre-merge-commit",
    "prepare-commit-msg",
    "reference-transaction",
];

/// The user's own `git`.
#[derive(Clone)]
pub struct Git {
    programs: Programs,
    /// The user has asked for what is done, and is there to sign it.
    pub(crate) is_attended: bool,
}

/// What a folder belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    /// Git's own folder, shared by all worktrees.
    pub path: PathBuf,
    /// Where the folder is in its checkout. Empty if it is the whole of it.
    pub inside: PathBuf,
    /// `None` before the first commit.
    pub commit: Option<CommitId>,
    /// `None` if a commit is checked out and not a branch.
    pub branch: Option<String>,
}

/// A folder in which files of a repository are checked out, by the user or by mia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    pub path: PathBuf,
    pub branch: Option<String>,
    /// The folder is gone, and nobody has asked git to keep its place.
    pub gone: bool,
}

/// Where a command works.
#[derive(Clone, Copy)]
pub(crate) enum Place<'a> {
    /// In a folder of the user's, as git finds it.
    Folder(&'a Path),
    /// On branches and commits only.
    Repository(&'a Path),
    /// In a worker's worktree. Git is told where everything is, because an agent can change
    /// the files that usually say so, and with them whose configuration counts.
    Worktree(&'a Worktree),
}

impl Git {
    /// `environment` is what git gets to see: usually that of mia itself, or of the user's
    /// login shell.
    pub fn new(
        environment: impl IntoIterator<Item = (OsString, OsString)>,
        cancel: Cancel,
    ) -> Self {
        let environment = environment.into_iter().filter(|(name, _)| {
            let among = |names: &[&str]| names.iter().any(|&other| other == name);
            #[cfg(unix)]
            let is_git = name.as_bytes().starts_with(b"GIT_");
            #[cfg(windows)]
            let is_git = name.as_encoded_bytes().starts_with(b"GIT_");
            if is_git {
                among(&KEPT)
            } else {
                !among(&DROPPED)
            }
        });
        Self {
            programs: Programs::new(environment, cancel),
            is_attended: true,
        }
    }

    /// The same git for what mia does without the user. Commits run no hooks and are not signed.
    pub fn unattended(&self) -> Self {
        Self {
            is_attended: false,
            ..self.clone()
        }
    }

    /// Looks up the repository that `folder` is in.
    ///
    /// Safe before the user trusts the folder: nothing that a repository brings along is run.
    pub fn repository(&self, folder: &Path) -> Result<Repository, Error> {
        self.check_version(folder)?;
        let ask = |args: &[&str]| self.call(Place::Folder(folder), "rev-parse").args(args);
        let path = ask(&["--path-format=absolute", "--git-common-dir"]).output();
        let path = path.map_err(|error| match error {
            Error::Failed { .. } if !folder.ancestors().any(|a| a.join(".git").exists()) => {
                Error::NotARepository
            }
            error => error,
        })?;
        let (born, commit) = ask(&["--verify", "--quiet", "HEAD"]).answer()?;
        Ok(Repository {
            path: path_from(line(&path)),
            inside: path_from(line(&ask(&["--show-prefix"]).output()?))
                .components()
                .collect(),
            commit: born.then(|| commit_id(&commit)),
            branch: self.branch(Place::Folder(folder))?,
        })
    }

    /// A path that git finds from a folder of the user's, by the name of the option for it.
    pub(crate) fn locate(&self, folder: &Path, option: &str) -> Result<PathBuf, Error> {
        let call = self.call(Place::Folder(folder), "rev-parse");
        let path = call.args(["--path-format=absolute", option]).output()?;
        Ok(path_from(line(&path)))
    }

    fn check_version(&self, folder: &Path) -> Result<(), Error> {
        let output = self.call(Place::Folder(folder), "version").output()?;
        let output = String::from_utf8_lossy(&output);
        let version = output.split_whitespace().nth(2).unwrap_or_default();
        let mut numbers = version.split('.').map_while(|number| number.parse().ok());
        match (numbers.next(), numbers.next()) {
            (Some(major), Some(minor)) if (major, minor) >= OLDEST => Ok(()),
            _ => Err(Error::TooOld(version.into())),
        }
    }

    /// All checkouts of a repository: the user's own, and the worktrees of theirs and of mia.
    pub fn checkouts(&self, repository: &Path) -> Result<Vec<Checkout>, Error> {
        let call = self.call(Place::Repository(repository), "worktree");
        let output = call.args(["list", "--porcelain", "-z"]).output()?;
        let mut checkouts = Vec::new();
        for field in output.split(|&byte| byte == 0) {
            if let Some(path) = field.strip_prefix(b"worktree ") {
                checkouts.push(Checkout {
                    path: path_from(path),
                    branch: None,
                    gone: false,
                });
            } else if let Some(checkout) = checkouts.last_mut() {
                if let Some(name) = field.strip_prefix(b"branch ") {
                    checkout.branch = Some(branch_name(name));
                } else if field.starts_with(b"prunable") {
                    checkout.gone = true;
                }
            }
        }
        Ok(checkouts)
    }

    /// The branch that is checked out.
    pub(crate) fn branch(&self, place: Place) -> Result<Option<String>, Error> {
        let call = self.call(place, "symbolic-ref").args(["--quiet", "HEAD"]);
        let (on_branch, name) = call.answer()?;
        Ok(on_branch.then(|| branch_name(line(&name))))
    }

    /// The last commit of a branch, or `None` if there is no such branch.
    pub(crate) fn tip(&self, repository: &Path, branch: &str) -> Result<Option<CommitId>, Error> {
        let call = self.call(Place::Repository(repository), "rev-parse");
        let call = call.args(["--verify", "--quiet"]).arg(reference(branch));
        let (found, commit) = call.answer()?;
        Ok(found.then(|| commit_id(&commit)))
    }

    /// The branch to merge into with its last commit, or `None` if there is none any more.
    pub(crate) fn target_tip<'a>(
        &self,
        worktree: &'a Worktree,
    ) -> Result<Option<(&'a str, CommitId)>, Error> {
        let Some(target) = &worktree.target else {
            return Ok(None);
        };
        let tip = self.tip(&worktree.repository, target)?;
        Ok(tip.map(|tip| (&**target, tip)))
    }

    /// Prepares a command that runs no hooks.
    pub(crate) fn call(&self, place: Place, command: &str) -> Call {
        let call = self.program("git", place).arg(command);
        let call = call.set("core.hooksPath", "/dev/null");
        // Newer versions of git also take hooks from the configuration.
        SILENCED.iter().fold(call, |call, event| {
            call.set(&format!("hook.{event}.enabled"), "false")
        })
    }

    /// Prepares a command that runs the hooks the user has set up for the project, if the user
    /// has asked for what it does.
    pub(crate) fn call_with_hooks(&self, place: Place, command: &str) -> Call {
        if self.is_attended {
            self.program("git", place).arg(command)
        } else {
            self.call(place, command).set("commit.gpgSign", "false")
        }
    }

    /// Prepares a program that is git or uses it.
    pub(crate) fn program(&self, program: &'static str, place: Place) -> Call {
        let call = match place {
            Place::Folder(folder) => self.programs.call(program, folder),
            Place::Repository(path) => self.programs.call(program, path).env("GIT_DIR", path),
            Place::Worktree(worktree) => self
                .programs
                .call(program, &worktree.path)
                .env("GIT_DIR", private_dir(worktree))
                .env("GIT_COMMON_DIR", &worktree.repository)
                .env("GIT_WORK_TREE", &worktree.path),
        };
        call.env("GIT_ADVICE", "0")
            // The user's own work in the same folder never finds the index locked.
            .env("GIT_OPTIONAL_LOCKS", "0")
            // Whoever asks for a password opens a window or fails. Nobody watches a terminal.
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("TERM", "dumb")
            .set("core.fsmonitor", "false")
    }

    pub(crate) fn uncancelable(&self) -> Self {
        Self {
            programs: self.programs.uncancelable(),
            ..self.clone()
        }
    }
}

/// Where git keeps what belongs to this worktree alone, such as its index.
pub(crate) fn private_dir(worktree: &Worktree) -> PathBuf {
    let name = worktree.path.file_name().unwrap_or_default();
    worktree.repository.join("worktrees").join(name)
}

pub(crate) fn reference(branch: &str) -> String {
    format!("refs/heads/{branch}")
}

#[cfg(unix)]
pub(crate) fn path_from(bytes: &[u8]) -> PathBuf {
    OsString::from_vec(bytes.into()).into()
}

#[cfg(windows)]
pub(crate) fn path_from(bytes: &[u8]) -> PathBuf {
    String::from_utf8_lossy(bytes).into_owned().into()
}

pub(crate) fn commit_id(output: &[u8]) -> CommitId {
    CommitId(String::from_utf8_lossy(line(output)).into_owned())
}

/// Output that is one line, without the end of that line.
#[cfg(unix)]
pub(crate) fn line(output: &[u8]) -> &[u8] {
    output.strip_suffix(b"\n").unwrap_or(output)
}

/// Output that is one line, without the end of that line.
#[cfg(windows)]
pub(crate) fn line(output: &[u8]) -> &[u8] {
    output
        .strip_suffix(b"\r\n")
        .or_else(|| output.strip_suffix(b"\n"))
        .unwrap_or(output)
}

fn branch_name(reference: &[u8]) -> String {
    let name = reference.strip_prefix(b"refs/heads/").unwrap_or(reference);
    String::from_utf8_lossy(name).into_owned()
}

/// Joins paths as git's `-z` options expect them.
#[cfg(unix)]
pub(crate) fn separated(paths: &[PathBuf]) -> Vec<u8> {
    let paths = paths.iter().map(|path| path.as_os_str());
    paths
        .flat_map(|path: &OsStr| [path.as_bytes(), b"\0"].concat())
        .collect()
}

/// Joins paths as git's `-z` options expect them.
#[cfg(windows)]
pub(crate) fn separated(paths: &[PathBuf]) -> Vec<u8> {
    paths
        .iter()
        .flat_map(|path| [path.to_string_lossy().as_bytes(), b"\0"].concat())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_null_separated_paths_keep_their_names() {
        assert_eq!(line(b"abc\n"), b"abc");
        #[cfg(windows)]
        assert_eq!(line(b"abc\r\n"), b"abc");
        assert_eq!(path_from(b"src/main.rs"), PathBuf::from("src/main.rs"));
        assert_eq!(
            separated(&[PathBuf::from("a"), PathBuf::from("src/解码.rs")]),
            "a\0src/解码.rs\0".as_bytes()
        );
    }
}
