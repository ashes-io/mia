use std::{
    collections::HashMap,
    fs::{self, File},
    io,
    ops::Deref,
    path::{Path, PathBuf},
    sync::Arc,
};

use mia_domain::{
    ChangeKind, ChangedFile, Changes, CommitId, Content, FileKind, Snapshot, TrustedFolder,
    Worktree,
};
use tempfile::TempDir;

use crate::{
    Error, Git,
    git::{Place, commit_id, line, path_from, private_dir},
    program::Call,
    status::Status,
};

/// The largest file whose lines are compared, in bytes.
const LARGE: u64 = 8 * 1024 * 1024;

/// How much of the new files in the user's own folder is copied to be compared, in bytes. There
/// can be anything, for example a dump or what a package manager has fetched.
const ROOM: u64 = 8 * LARGE;

/// One look at a checkout. It keeps what is needed to compare the files, and does not change when
/// the worker goes on.
#[derive(Clone, Debug)]
pub struct Look {
    pub changes: Arc<Changes>,
    pub(crate) contents: Contents,
}

/// Where the content of a checkout's files can be read.
#[derive(Clone, Debug)]
pub(crate) struct Contents {
    pub repository: PathBuf,
    /// What is in no commit. `None` if everything is committed.
    aside: Option<Arc<Aside>>,
}

impl Deref for Look {
    type Target = Changes;

    fn deref(&self) -> &Changes {
        &self.changes
    }
}

/// A copy of a checkout's index, with room for the content of files that are not committed. So
/// nothing is written to the user's repository only because someone looks.
#[derive(Debug)]
struct Aside(TempDir);

impl Git {
    /// Finds out what a worker has changed. The answer does not change when the worker goes on.
    ///
    /// Runs the filters that the user's or the project's configuration sets up for files, such
    /// as Git LFS, but no hooks and no other programs that a repository can name.
    pub fn changes(&self, worktree: &Worktree) -> Result<Look, Error> {
        let place = Place::Worktree(worktree);
        let status = self.status(place)?;
        let (snapshot, contents) = self.snapshot(worktree, &status)?;
        let base = match &status.head {
            Some(head) => self.shared_commit(worktree, head)?,
            None => worktree.start.clone(),
        };
        let changes = Arc::new(Changes {
            files: self.changed_files(place, &base.0, &snapshot, &contents)?,
            snapshot,
            base: Some(base),
            uncommitted: status.uncommitted,
            repositories: status.repositories,
        });
        Ok(Look { changes, contents })
    }

    /// Finds out what is not committed in the checkout that a project's own folder is in, no
    /// matter who has changed it, and which branch that is. Runs the same as
    /// [`changes`](Self::changes).
    pub fn uncommitted(&self, project: &TrustedFolder) -> Result<(Look, Option<String>), Error> {
        let repository = self.repository(project.path())?;
        let ask = |what: &str| {
            let call = self.call(Place::Folder(project.path()), "rev-parse");
            let path = call.args(["--path-format=absolute", what]).output()?;
            Ok::<_, Error>(path_from(line(&path)))
        };
        let (folder, private) = (ask("--show-toplevel")?, ask("--git-dir")?);
        let place = Place::Folder(&folder);
        let mut status = self.status(place)?;
        let large = status.leave_large(&folder, LARGE, ROOM);
        let (snapshot, contents) = self.record(place, &repository.path, &status, || {
            Aside::new(tempfile::tempdir()?, &private, &repository.path)
        })?;
        let base = match &status.head {
            Some(head) => head.0.clone(),
            None => {
                let nothing = contents.see(self.call(place, "mktree")).input("");
                commit_id(&nothing.output()?).0
            }
        };
        let mut files = self.changed_files(place, &base, &snapshot, &contents)?;
        files.extend(large.into_iter().map(|(path, size)| ChangedFile {
            path,
            kind: ChangeKind::Created,
            file: FileKind::File,
            was: None,
            content: Content::TooLarge {
                before: 0,
                after: size,
            },
            before: None,
            after: None,
        }));
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let changes = Arc::new(Changes {
            files,
            snapshot,
            base: status.head,
            uncommitted: status.uncommitted,
            repositories: status.repositories,
        });
        Ok((Look { changes, contents }, repository.branch))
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
    pub(crate) fn snapshot(
        &self,
        worktree: &Worktree,
        status: &Status,
    ) -> Result<(Snapshot, Contents), Error> {
        let repository = &worktree.repository;
        self.record(Place::Worktree(worktree), repository, status, || {
            // Here it goes away with the worktree, even if mia crashes.
            let private = private_dir(worktree);
            let mut folder = tempfile::Builder::new();
            let folder = folder.prefix("mia-").tempdir_in(&private)?;
            Aside::new(folder, &private, repository)
        })
    }

    fn record(
        &self,
        place: Place,
        repository: &Path,
        status: &Status,
        aside: impl FnOnce() -> io::Result<Aside>,
    ) -> Result<(Snapshot, Contents), Error> {
        let mut contents = Contents::of(repository);
        let tree = match &status.head {
            Some(head) if status.uncommitted.is_empty() => {
                let call = self.call(Place::Repository(repository), "rev-parse");
                call.arg("--verify").arg(format!("{head}^{{tree}}"))
            }
            _ => {
                contents.aside = Some(Arc::new(aside()?));
                self.stage(place, status, |call| contents.see(call))?;
                contents.see(self.call(place, "write-tree"))
            }
        };
        let snapshot = Snapshot {
            head: status.head.clone(),
            tree: String::from_utf8_lossy(line(&tree.output()?)).into_owned(),
        };
        Ok((snapshot, contents))
    }

    fn changed_files(
        &self,
        place: Place,
        base: &str,
        snapshot: &Snapshot,
        contents: &Contents,
    ) -> Result<Vec<ChangedFile>, Error> {
        let call = self.call(place, "diff-tree").args([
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
        let output = contents
            .see(without_large_files(call))
            .args([base, &snapshot.tree])
            .output()?;
        let mut files = parse(&output).ok_or_else(unreadable)?;
        self.measure(contents, &mut files)?;
        Ok(files)
    }

    /// Fills in the sizes of all files whose lines git has not compared. It calls them binary,
    /// also those that are only too large.
    fn measure(&self, contents: &Contents, files: &mut [ChangedFile]) -> Result<(), Error> {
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
        let call = self.call_about(contents, "cat-file");
        let call = call.arg("--batch-check=%(objectname) %(objectsize)");
        let output = call.input(names.join("\n")).output()?;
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

    /// Prepares a command about the content of files.
    pub(crate) fn call_about(&self, contents: &Contents, command: &str) -> Call {
        let place = Place::Repository(&contents.repository);
        contents.see(self.call(place, command))
    }
}

impl Contents {
    /// What is committed in a repository.
    pub fn of(repository: &Path) -> Self {
        Self {
            repository: repository.into(),
            aside: None,
        }
    }

    /// Lets a command see the files as they were.
    pub fn see(&self, call: Call) -> Call {
        match &self.aside {
            Some(aside) => aside.lead(call),
            None => call,
        }
    }
}

/// Keeps a command from comparing the lines of large files.
pub(crate) fn without_large_files(call: Call) -> Call {
    call.set("core.bigFileThreshold", &LARGE.to_string())
}

impl Aside {
    // shortcut: holds a copy of every uncommitted file, however large. If that hurts, have git
    // only name the largest instead of storing them.
    /// `private` is where git keeps what belongs to the checkout alone.
    fn new(folder: TempDir, private: &Path, repository: &Path) -> io::Result<Self> {
        copy_index(&private.join("index"), &folder.path().join("index"))?;
        let info = folder.path().join("objects/info");
        fs::create_dir_all(&info)?;
        let objects = repository.join("objects");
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
fn parse(output: &[u8]) -> Option<Vec<ChangedFile>> {
    let mut fields = output.split(|&byte| byte == 0).peekable();
    let mut files = Vec::new();
    while let Some(about) = fields.next_if(|field| field.starts_with(b":")) {
        let about = str::from_utf8(&about[1..]).ok()?;
        let [mode_before, mode_after, before, after, status] =
            about.split(' ').collect::<Vec<_>>().try_into().ok()?;
        let first = path_from(fields.next()?);
        let (kind, path) = match status.as_bytes().first()? {
            b'A' => (ChangeKind::Created, first),
            b'D' => (ChangeKind::Deleted, first),
            b'R' => {
                let from = first.to_string_lossy().into_owned();
                (ChangeKind::Moved { from }, path_from(fields.next()?))
            }
            _ => (ChangeKind::Edited, first),
        };
        let (was, is) = (file_kind(mode_before), file_kind(mode_after));
        files.push(ChangedFile {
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
