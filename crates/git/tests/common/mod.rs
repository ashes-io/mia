#![allow(dead_code)] // Each test file uses its own part of these helpers.

pub mod github;
mod script;

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use mia_domain::{Cancel, CommitId, Project, SessionId, TrustedFolder, Worktree};
use mia_git::Git;
use tempfile::TempDir;
use uuid::Uuid;

/// A user with a project called `decoder`, on the branch `main` with one commit.
pub struct User {
    _folder: TempDir,
    /// Everything of this user's is in here.
    pub folder: PathBuf,
    pub project: PathBuf,
    /// Where mia keeps worktrees.
    pub worktrees: PathBuf,
}

impl User {
    pub fn new() -> Self {
        Self::without_project().with_project()
    }

    pub fn without_project() -> Self {
        Self::within(&env::temp_dir())
    }

    pub fn with_project(self) -> Self {
        self.git(&self.folder, &["init", "--quiet", "decoder"]);
        write(&self.project, "src/main.rs", "fn main() {}\n");
        write(&self.project, "README.md", "# Decoder\n");
        self.commit_all(&self.project, "Begin");
        self
    }

    /// A user without a project whose folder is in this one.
    pub fn within(folder: &Path) -> Self {
        let temporary = tempfile::tempdir_in(folder).unwrap();
        let folder = temporary.path().canonicalize().unwrap();
        let user = Self {
            project: folder.join("decoder"),
            worktrees: folder.join("mia/worktrees"),
            folder,
            _folder: temporary,
        };
        write(
            &user.folder,
            ".gitconfig",
            "[user]\nname = 青\nemail = qing@example.com\n[init]\ndefaultBranch = main\n",
        );
        user
    }

    /// Adds to the user's own configuration.
    pub fn configure(&self, text: &str) {
        let path = self.folder.join(".gitconfig");
        let old = fs::read_to_string(&path).unwrap();
        fs::write(path, old + text).unwrap();
    }

    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        vec![
            ("PATH".into(), env::var_os("PATH").unwrap()),
            ("HOME".into(), self.folder.clone().into()),
        ]
    }

    pub fn mia(&self) -> Git {
        self.mia_until(&Cancel::new())
    }

    pub fn mia_until(&self, cancel: &Cancel) -> Git {
        Git::new(self.environment(), cancel.clone())
    }

    /// What the user or an agent does with git, and what git says to it.
    #[track_caller]
    pub fn git(&self, folder: &Path, args: &[&str]) -> String {
        let (succeeded, output) = self.try_git(folder, args);
        assert!(succeeded, "git {args:?}: {output}");
        output
    }

    pub fn try_git(&self, folder: &Path, args: &[&str]) -> (bool, String) {
        let output = Command::new("git")
            .args(args)
            .current_dir(folder)
            .env_clear()
            .envs(self.environment())
            .output()
            .unwrap();
        let said = if output.status.success() {
            output.stdout
        } else {
            output.stderr
        };
        let said = String::from_utf8_lossy(&said).trim_end().to_owned();
        (output.status.success(), said)
    }

    pub fn commit_all(&self, folder: &Path, message: &str) -> CommitId {
        self.git(folder, &["add", "--all"]);
        self.git(folder, &["commit", "--quiet", "--message", message]);
        self.commit(folder, "HEAD")
    }

    #[track_caller]
    pub fn commit(&self, folder: &Path, name: &str) -> CommitId {
        CommitId(self.git(folder, &["rev-parse", "--verify", name]))
    }

    /// A worktree for a job in the project.
    #[track_caller]
    pub fn worktree(&self) -> Worktree {
        let project = project(&self.project);
        let git = self.mia();
        let worktree = git.plan(&project, session(1), "Fix it", &self.worktrees);
        let worktree = worktree.unwrap();
        git.ensure(&worktree).unwrap();
        worktree
    }

    /// Sets up every hook git has for work like mia's, as a file and in the project's
    /// configuration, which newer versions know. Each adds its name to the file `trace`.
    pub fn trace_hooks(&self, trace: &Path) {
        for hook in [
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
        ] {
            let command = format!("echo {hook} >> {}", trace.display());
            self.script(&self.project.join(".git/hooks").join(hook), &command);
            let name = format!("hook.trace-{hook}");
            for (key, value) in [("event", hook), ("command", &command)] {
                self.git(&self.project, &["config", &format!("{name}.{key}"), value]);
            }
        }
    }

    pub fn script(&self, path: &Path, commands: &str) {
        script::write(path, commands);
    }
}

/// A folder that the user has added as a project and trusts.
pub fn project(path: &Path) -> TrustedFolder {
    let project = Project {
        id: Uuid::from_u128(1).into(),
        name: "解码器".into(),
        path: path.into(),
        trusted: true,
        lasting_logins: false,
        leftovers: Default::default(),
    };
    project.folder().unwrap()
}

/// A session whose id ends in the digits of `n`.
pub fn session(n: u128) -> SessionId {
    Uuid::from_u128(0x0192_6d3c_0000_7000_8000_0000_0000_0000 + n).into()
}

pub fn write(folder: &Path, path: impl AsRef<Path>, content: impl AsRef<[u8]>) {
    let path = folder.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

pub fn read(folder: &Path, path: impl AsRef<Path>) -> String {
    fs::read_to_string(folder.join(path)).unwrap()
}

pub fn paths<const N: usize>(paths: [&str; N]) -> Vec<PathBuf> {
    paths.map(PathBuf::from).into()
}
