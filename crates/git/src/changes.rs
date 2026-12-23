use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use mia_domain::{CommitId, Worktree};
use tempfile::TempDir;

use crate::{
    Error, Git,
    git::{Place, commit_id, line, path_from, private_dir},
    program::Call,
    status::Status,
};

/// The largest file whose lines are compared, in bytes.
const LARGE: u64 = 2 * 1024 * 1024;

/// All that a worker did, committed or not, as it was at one moment.
#[derive(Clone, Debug)]
pub struct Changes {
    /// What the files are compared with: the last commit that the work shares with its target,
    /// so that what others did in the meantime is no part of it.
    pub base: CommitId,
    pub files: Vec<FileChange>,
    /// Those files, and others, whose last changes are in no commit yet.
    pub uncommitted: Vec<PathBuf>,
    /// Folders with a repository of their own, for example a clone the agent made. Their content
    /// is not shown, and no commit will hold it.
    pub repositories: Vec<PathBuf>,
    pub(crate) snapshot: Snapshot,
    repository: PathBuf,
}

/// What happened to one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Where the file is, or was if it is deleted, starting from the worktree. Names can hold
    /// anything but NUL, also line ends and bytes that are not UTF-8.
    pub path: PathBuf,
    pub kind: ChangeKind,
    pub file: FileKind,
    /// What it was before, if that was something else.
    pub was: Option<FileKind>,
    pub content: Content,
    pub(crate) before: Option<String>,
    pub(crate) after: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    /// The file may have been modified too.
    Renamed {
        from: PathBuf,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    File,
    Executable,
    /// A symbolic link. Its content is where it points, and nobody has followed it.
    Link,
    /// A submodule. Its content is the commit it is at.
    Repository,
}

/// What there is to see of a changed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// The number of lines added and removed. Both are 0 if only the name or the kind of the
    /// file changed. [`Git::diff`] has the lines.
    Text { added: usize, removed: usize },
    /// Sizes in bytes.
    Binary { before: u64, after: u64 },
    /// Text or not, it is too large to be compared. Sizes in bytes.
    TooLarge { before: u64, after: u64 },
    /// Another commit of a submodule.
    Repository,
}

/// The files of a worktree at one moment, as git names them.
#[derive(Clone, Debug)]
pub(crate) struct Snapshot {
    pub head: Option<CommitId>,
    pub tree: String,
    /// `None` if everything is committed.
    aside: Option<Arc<Aside>>,
}

/// A copy of a worktree's index, with room for the content of files that are not committed. So
/// nothing is written to the user's repository only because someone looks.
#[derive(Debug)]
struct Aside(TempDir);

impl Changes {
    /// How many lines were added and removed in all files.
    pub fn count(&self) -> (usize, usize) {
        let counts = self.files.iter().map(|file| match file.content {
            Content::Text { added, removed } => (added, removed),
            _ => (0, 0),
        });
        counts.fold((0, 0), |sum, file| (sum.0 + file.0, sum.1 + file.1))
    }
}

impl Git {
    /// Finds out what a worker has changed. The answer does not change when the worker goes on.
    ///
    /// Runs the filters that the user's or the project's configuration sets up for files, such
    /// as Git LFS, but no hooks and no other programs that a repository can name.
    pub fn changes(&self, worktree: &Worktree) -> Result<Changes, Error> {
        let status = self.status(Place::Worktree(worktree))?;
        let snapshot = self.snapshot(worktree, &status)?;
        let base = match &status.head {
            Some(head) => self.shared_commit(worktree, head)?,
            None => worktree.start.clone(),
        };
        Ok(Changes {
            files: self.compare(worktree, &base, &snapshot)?,
            base,
            uncommitted: status.uncommitted,
            repositories: status.repositories,
            snapshot,
            repository: worktree.repository.clone(),
        })
    }

    /// The last commit that `head` has in common with its target or with where it started.
    fn shared_commit(&self, worktree: &Worktree, head: &CommitId) -> Result<CommitId, Error> {
        let target = self.target_tip(worktree)?.map(|(_, tip)| tip.0);
        let call = self.call(Place::Repository(&worktree.repository), "merge-base");
        let call = call.args([&head.0, &worktree.start.0]).args(target);
        let (found, commit) = call.answer()?;
        Ok(match found {
            true => commit_id(&commit),
            false => worktree.start.clone(),
        })
    }

    /// Records the files as they are. Neither the index nor the repository changes.
    pub(crate) fn snapshot(&self, worktree: &Worktree, status: &Status) -> Result<Snapshot, Error> {
        let mut snapshot = Snapshot {
            head: status.head.clone(),
            tree: String::new(),
            aside: None,
        };
        let tree = match &status.head {
            Some(head) if status.uncommitted.is_empty() => {
                let call = self.call(Place::Repository(&worktree.repository), "rev-parse");
                call.arg("--verify").arg(format!("{head}^{{tree}}"))
            }
            _ => {
                snapshot.aside = Some(Arc::new(Aside::new(worktree)?));
                self.stage(worktree, status, |call| snapshot.see(call))?;
                snapshot.see(self.call(Place::Worktree(worktree), "write-tree"))
            }
        };
        snapshot.tree = String::from_utf8_lossy(line(&tree.output()?)).into_owned();
        Ok(snapshot)
    }

    fn compare(
        &self,
        worktree: &Worktree,
        base: &CommitId,
        snapshot: &Snapshot,
    ) -> Result<Vec<FileChange>, Error> {
        let call = self.call(Place::Worktree(worktree), "diff-tree").args([
            "-r",
            "-z",
            "--raw",
            "--numstat",
            "--no-abbrev",
            "--find-renames",
            "--no-ext-diff",
            "--no-textconv",
            // Otherwise a file in the worktree could hide them.
            "--ignore-submodules=none",
        ]);
        let output = snapshot
            .see(call)
            .args([&base.0, &snapshot.tree])
            .output()?;
        let mut files = parse(&output).ok_or_else(unreadable)?;
        self.measure(worktree, snapshot, &mut files)?;
        Ok(files)
    }

    /// Fills in the sizes of all files whose lines git has not compared. It calls them binary,
    /// also those that are only too large.
    fn measure(
        &self,
        worktree: &Worktree,
        snapshot: &Snapshot,
        files: &mut [FileChange],
    ) -> Result<(), Error> {
        let names: Vec<_> = files
            .iter()
            .filter(|file| matches!(file.content, Content::Binary { .. }))
            .flat_map(|file| [&file.before, &file.after])
            .flatten()
            .cloned()
            .collect();
        if names.is_empty() {
            return Ok(());
        }
        let call = self.call(Place::Repository(&worktree.repository), "cat-file");
        let call = call.arg("--batch-check=%(objectname) %(objectsize)");
        let output = snapshot.see(call).input(names.join("\n")).output()?;
        let output = String::from_utf8_lossy(&output);
        let sizes: HashMap<_, u64> = output
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(name, size)| Some((name, size.parse().ok()?)))
            .collect();
        let size = |name: &Option<String>| {
            let name = name.as_deref();
            name.and_then(|name| sizes.get(name)).copied().unwrap_or(0)
        };
        for file in files {
            if let Content::Binary { .. } = file.content {
                let (before, after) = (size(&file.before), size(&file.after));
                file.content = if before.max(after) > LARGE {
                    Content::TooLarge { before, after }
                } else {
                    Content::Binary { before, after }
                };
            }
        }
        Ok(())
    }

    /// Prepares a command about the content of files in `changes`.
    pub(crate) fn call_about(&self, changes: &Changes, command: &str) -> Call {
        let place = Place::Repository(&changes.repository);
        changes.snapshot.see(self.call(place, command))
    }
}

impl Snapshot {
    /// Lets a command see the files as they were, and keeps it from comparing large ones.
    fn see(&self, call: Call) -> Call {
        let call = call.set("core.bigFileThreshold", &LARGE.to_string());
        match &self.aside {
            Some(aside) => aside.lead(call),
            None => call,
        }
    }
}

impl Aside {
    // shortcut: holds a copy of every uncommitted file, however large. If that hurts, have git
    // only name the largest instead of storing them.
    fn new(worktree: &Worktree) -> io::Result<Self> {
        // Here it goes away with the worktree, even if mia crashes.
        let private = private_dir(worktree);
        let folder = tempfile::Builder::new()
            .prefix("mia-")
            .tempdir_in(&private)?;
        copy_index(&private.join("index"), &folder.path().join("index"))?;
        let info = folder.path().join("objects/info");
        fs::create_dir_all(&info)?;
        let objects = worktree.repository.join("objects");
        let objects = [objects.as_os_str().as_encoded_bytes(), b"\n"].concat();
        fs::write(info.join("alternates"), objects)?;
        Ok(Self(folder))
    }

    /// Makes a command read and write here instead of in the repository.
    fn lead(&self, call: Call) -> Call {
        call.env("GIT_INDEX_FILE", self.0.path().join("index"))
            .env("GIT_OBJECT_DIRECTORY", self.0.path().join("objects"))
            .set("core.splitIndex", "false")
            .set("core.compression", "0")
            .set("core.looseCompression", "0")
            .set("pack.compression", "0")
    }
}

/// Copies an index with its age. Git looks closer at files that are not older than their index.
fn copy_index(from: &Path, to: &Path) -> io::Result<()> {
    match fs::copy(from, to) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        copied => {
            copied?;
            let modified = from.metadata()?.modified()?;
            File::options().write(true).open(to)?.set_modified(modified)
        }
    }
}

/// Reads what `git diff-tree --raw --numstat -z` says: first a line about each file as a whole,
/// `:mode mode name name status`, then one with its numbers of lines, `added removed`, both with
/// the paths, and in the same order.
fn parse(output: &[u8]) -> Option<Vec<FileChange>> {
    let mut fields = output.split(|&byte| byte == 0).peekable();
    let mut files = Vec::new();
    while let Some(about) = fields.next_if(|field| field.starts_with(b":")) {
        let about = str::from_utf8(&about[1..]).ok()?;
        let [mode_before, mode_after, before, after, status] =
            about.split(' ').collect::<Vec<_>>().try_into().ok()?;
        let first = path_from(fields.next()?);
        let (kind, path) = match status.as_bytes().first()? {
            b'A' => (ChangeKind::Added, first),
            b'D' => (ChangeKind::Deleted, first),
            b'R' => (
                ChangeKind::Renamed { from: first },
                path_from(fields.next()?),
            ),
            _ => (ChangeKind::Modified, first),
        };
        let (was, is) = (file_kind(mode_before), file_kind(mode_after));
        files.push(FileChange {
            path,
            kind,
            file: is.or(was)?,
            was: was.filter(|_| is.is_some() && is != was),
            content: Content::Repository,
            before: was.map(|_| before.into()),
            after: is.map(|_| after.into()),
        });
    }
    for file in &mut files {
        let field = fields.next()?;
        let mut parts = field.splitn(3, |&byte| byte == b'\t');
        let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
        if path.is_empty() {
            // The names of a renamed file follow by themselves.
            fields.nth(1)?;
        }
        if file.file == FileKind::Repository || file.was == Some(FileKind::Repository) {
            continue;
        }
        let number = |text| str::from_utf8(text).ok()?.parse().ok();
        file.content = match (number(added), number(removed)) {
            (Some(added), Some(removed)) => Content::Text { added, removed },
            _ => Content::Binary {
                before: 0,
                after: 0,
            },
        };
    }
    Some(files)
}

/// `None` if there is no file.
fn file_kind(mode: &str) -> Option<FileKind> {
    match mode {
        "000000" => None,
        "100755" => Some(FileKind::Executable),
        "120000" => Some(FileKind::Link),
        "160000" => Some(FileKind::Repository),
        _ => Some(FileKind::File),
    }
}

fn unreadable() -> Error {
    io::Error::new(io::ErrorKind::InvalidData, "git gave an unexpected answer").into()
}
