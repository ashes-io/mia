use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsStr,
    fs,
    io::{self, Write as _},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
};
#[cfg(unix)]
use std::{
    fs::{DirBuilder, File},
    os::unix::fs::DirBuilderExt as _,
};

use jiff::Timestamp;
use mia_domain::{
    BotFile, MemoryEdit, MemoryError, MemoryOutcome, ProjectId, Space, Written, apply_memory_edit,
};
use tempfile::NamedTempFile;

/// Project-wide shared memory, as Markdown files: `MEMORY.md` and `memory/<topic>.md`.
/// Shared by every bot and session working in the same project.
#[derive(Clone, Debug)]
pub struct ProjectFolder {
    path: PathBuf,
}

/// What a bot remembers in one space, as Markdown files: `MEMORY.md` and `memory/<topic>.md`. Its
/// identity, `IDENTITY.md`, is the same file in all spaces, in the folder of the one without a
/// project. When the space belongs to a project, it also sees that project's shared memory.
/// The user and the bot may change them at any time, so every call looks at what is there now.
#[derive(Clone, Debug)]
pub struct SpaceFolder {
    path: PathBuf,
    identity: PathBuf,
    project: Option<ProjectFolder>,
}

#[derive(Debug, thiserror::Error)]
pub enum BotFileError {
    #[error("the file has changed since it was read")]
    Changed,
    #[error("the file is not UTF-8 text")]
    NotText,
    #[error("`{0}` cannot be the name of a topic")]
    TopicName(String),
    #[error("this space belongs to no project")]
    NoProject,
    #[error(transparent)]
    Memory(#[from] MemoryError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl ProjectFolder {
    /// `data` is mia's own folder.
    pub(crate) fn open(data: &Path, project: ProjectId) -> io::Result<Self> {
        let path = data.join("projects").join(project.to_string());
        create_folder(&path.join("memory"))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read(&self, topic: Option<&str>) -> Result<Option<String>, BotFileError> {
        read_utf8(&locate_memory(&self.path, topic)?)
    }

    pub fn topics(&self) -> io::Result<Vec<String>> {
        list_topics(&self.path)
    }

    pub fn files(&self) -> Result<BTreeMap<BotFile, Written>, BotFileError> {
        let mut files = BTreeMap::new();
        let topics = self.topics()?.into_iter().map(BotFile::ProjectTopic);
        for file in std::iter::once(BotFile::ProjectMemory).chain(topics) {
            let topic = match &file {
                BotFile::ProjectMemory => None,
                BotFile::ProjectTopic(topic) => Some(topic.as_str()),
                _ => continue,
            };
            let path = locate_memory(&self.path, topic)?;
            if let Some(written) = read_written(&path)? {
                files.insert(file, written);
            }
        }
        Ok(files)
    }

    pub fn write(
        &self,
        topic: Option<&str>,
        seen: Option<&str>,
        text: &str,
    ) -> Result<(), BotFileError> {
        let path = locate_memory(&self.path, topic)?;
        write_atomic_cas(&path, &self.path, seen, text)
    }

    pub fn edit(
        &self,
        topic: Option<&str>,
        edit: MemoryEdit,
        text: &str,
        target: Option<&str>,
    ) -> Result<MemoryOutcome, BotFileError> {
        let path = locate_memory(&self.path, topic)?;
        edit_atomic(&path, &self.path, edit, text, target)
    }
}

impl SpaceFolder {
    /// `data` is mia's own folder.
    pub(crate) fn open(data: &Path, space: Space) -> io::Result<Self> {
        let bot = data.join("bots").join(space.bot.to_string());
        let identity = bot.join("IDENTITY.md");
        let project = space
            .project
            .map(|project| ProjectFolder::open(data, project))
            .transpose()?;
        // The agent in the space without a project works in the folder of the bot, so what
        // belongs to projects is elsewhere.
        let path = space.project.map_or(bot, |project| {
            data.join("spaces")
                .join(project.to_string())
                .join(space.bot.to_string())
        });
        create_folder(&path.join("memory"))?;
        Ok(Self {
            path,
            identity,
            project,
        })
    }

    /// Where the bot works in this space, and what it may change there.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The shared memory folder of the space's project, if this space belongs to one.
    pub fn project(&self) -> Option<&ProjectFolder> {
        self.project.as_ref()
    }

    /// The text of a file, or `None` if there is no such file.
    pub fn read(&self, file: &BotFile) -> Result<Option<String>, BotFileError> {
        read_utf8(&self.locate(file)?)
    }

    /// All files there are, including the project's shared memory files when in a project space.
    pub fn files(&self) -> Result<BTreeMap<BotFile, Written>, BotFileError> {
        let topics = self.topics()?.into_iter().map(BotFile::Topic);
        let mut files = BTreeMap::new();
        for file in [BotFile::Identity, BotFile::Memory]
            .into_iter()
            .chain(topics)
        {
            let path = self.locate(&file)?;
            if let Some(written) = read_written(&path)? {
                files.insert(file, written);
            }
        }
        if let Some(project) = &self.project {
            files.extend(project.files()?);
        }
        Ok(files)
    }

    /// Replaces a file, or creates it. `seen` is what [`read`](Self::read) last returned: if
    /// someone has changed the file since, it stays as it is. Readers get either the old text
    /// or the new one, never a part.
    pub fn write(
        &self,
        file: &BotFile,
        seen: Option<&str>,
        text: &str,
    ) -> Result<(), BotFileError> {
        let path = self.locate(file)?;
        let fallback_dir = self.base_dir(file);
        write_atomic_cas(&path, fallback_dir, seen, text)
    }

    /// Atomically reads, normalizes/applies a structured memory edit, and persists under a
    /// per-file lock so concurrent sessions never clobber each other's updates.
    pub fn edit(
        &self,
        file: &BotFile,
        edit: MemoryEdit,
        text: &str,
        target: Option<&str>,
    ) -> Result<MemoryOutcome, BotFileError> {
        let path = self.locate(file)?;
        let fallback_dir = self.base_dir(file);
        edit_atomic(&path, fallback_dir, edit, text, target)
    }

    /// The names of all topics in the bot's memory, sorted.
    pub fn topics(&self) -> io::Result<Vec<String>> {
        list_topics(&self.path)
    }

    /// The names of all topics in the project's shared memory, sorted.
    pub fn project_topics(&self) -> io::Result<Vec<String>> {
        match &self.project {
            Some(project) => project.topics(),
            None => Ok(Vec::new()),
        }
    }

    fn base_dir(&self, file: &BotFile) -> &Path {
        match file {
            BotFile::ProjectMemory | BotFile::ProjectShortTermMemory | BotFile::ProjectTopic(_) => {
                self.project
                    .as_ref()
                    .map_or(&self.path, ProjectFolder::path)
            }
            BotFile::Identity | BotFile::Memory | BotFile::ShortTermMemory | BotFile::Topic(_) => {
                &self.path
            }
        }
    }

    fn locate(&self, file: &BotFile) -> Result<PathBuf, BotFileError> {
        match file {
            BotFile::Identity => Ok(self.identity.clone()),
            BotFile::Memory => Ok(self.path.join("MEMORY.md")),
            BotFile::ShortTermMemory => Ok(self.path.join("SHORT_TERM.md")),
            BotFile::Topic(topic) => locate_memory(&self.path, Some(topic)),
            BotFile::ProjectMemory => {
                let project = self.project.as_ref().ok_or(BotFileError::NoProject)?;
                locate_memory(&project.path, None)
            }
            BotFile::ProjectShortTermMemory => {
                let project = self.project.as_ref().ok_or(BotFileError::NoProject)?;
                Ok(project.path.join("SHORT_TERM.md"))
            }
            BotFile::ProjectTopic(topic) => {
                let project = self.project.as_ref().ok_or(BotFileError::NoProject)?;
                locate_memory(&project.path, Some(topic))
            }
        }
    }
}

fn locate_memory(root: &Path, topic: Option<&str>) -> Result<PathBuf, BotFileError> {
    match topic {
        None => Ok(root.join("MEMORY.md")),
        Some(topic) if is_topic(topic) => Ok(root.join("memory").join(format!("{topic}.md"))),
        Some(topic) => Err(BotFileError::TopicName(topic.to_owned())),
    }
}

fn read_utf8(path: &Path) -> Result<Option<String>, BotFileError> {
    match read_bytes(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| BotFileError::NotText),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn read_written(path: &Path) -> Result<Option<Written>, BotFileError> {
    let Some(text) = read_utf8(path)? else {
        return Ok(None);
    };
    let changed_at = path.metadata()?.modified().ok();
    let changed_at = changed_at.and_then(|time| Timestamp::try_from(time).ok());
    Ok(Some(Written { text, changed_at }))
}

fn list_topics(root: &Path) -> io::Result<Vec<String>> {
    let entries = match root.join("memory").read_dir() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut topics = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let name = path.file_name().and_then(OsStr::to_str);
        if let Some(topic) = name.and_then(|name| name.strip_suffix(".md"))
            && is_topic(topic)
            && path.is_file()
        {
            topics.push(topic.into());
        }
    }
    topics.sort();
    Ok(topics)
}

fn write_atomic_cas(
    path: &Path,
    fallback_dir: &Path,
    seen: Option<&str>,
    text: &str,
) -> Result<(), BotFileError> {
    let lock = file_lock(path);
    let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    if read_utf8(path)?.as_deref() != seen {
        return Err(BotFileError::Changed);
    }
    persist_text(path, fallback_dir, text)
}

fn edit_atomic(
    path: &Path,
    fallback_dir: &Path,
    edit: MemoryEdit,
    text: &str,
    target: Option<&str>,
) -> Result<MemoryOutcome, BotFileError> {
    let lock = file_lock(path);
    let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let existing = read_utf8(path)?;
    let outcome = apply_memory_edit(existing.as_deref(), edit, text, target)?;
    if outcome.changed {
        persist_text(path, fallback_dir, &outcome.content)?;
    }
    Ok(outcome)
}

fn persist_text(path: &Path, fallback_dir: &Path, text: &str) -> Result<(), BotFileError> {
    // What the user has replaced by a link stays one.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let folder = path.parent().unwrap_or(fallback_dir);
    create_folder(folder)?;
    let mut new = NamedTempFile::new_in(folder)?;
    new.write_all(text.as_bytes())?;
    if let Ok(old) = path.metadata() {
        new.as_file().set_permissions(old.permissions())?;
    }
    new.as_file().sync_all()?;
    persist_file(new, &path)?;
    // The new name is on the disk only once its folder is.
    sync_folder(folder)?;
    Ok(())
}

/// Serializes in-process writes to the same canonical file path so concurrent sessions never
/// interleave read-check-write steps.
fn file_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = lock_key(path);
    let mut map = LOCKS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    map.entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

fn lock_key(path: &Path) -> PathBuf {
    if let Ok(resolved) = path.canonicalize() {
        return resolved;
    }
    match (
        path.parent().and_then(|parent| parent.canonicalize().ok()),
        path.file_name(),
    ) {
        (Some(parent), Some(name)) => parent.join(name),
        _ => path.to_path_buf(),
    }
}

/// Whether this names a visible single-segment file inside `memory/`.
fn is_topic(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let is_single_normal = matches!(
        components.next(),
        Some(Component::Normal(part)) if part == OsStr::new(name)
    ) && components.next().is_none();
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && !name.contains("..")
        && !name.chars().any(char::is_control)
        && is_single_normal
}

/// Creates a folder, and those around it, for the user alone.
#[cfg(unix)]
pub fn create_folder(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

/// Creates a folder, and those around it.
#[cfg(windows)]
pub fn create_folder(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

#[cfg(unix)]
fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    fs::read(path)
}

#[cfg(windows)]
fn read_bytes(path: &Path) -> io::Result<Vec<u8>> {
    for _ in 0..50 {
        match fs::read(path) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            other => return other,
        }
    }
    fs::read(path)
}

#[cfg(unix)]
fn persist_file(new: NamedTempFile, path: &Path) -> io::Result<()> {
    new.persist(path).map(|_| ()).map_err(|error| error.error)
}

#[cfg(windows)]
fn persist_file(mut new: NamedTempFile, path: &Path) -> io::Result<()> {
    for _ in 0..50 {
        match new.persist(path) {
            Ok(_) => return Ok(()),
            Err(error) if error.error.kind() == io::ErrorKind::PermissionDenied => {
                new = error.file;
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            Err(error) => return Err(error.error),
        }
    }
    new.persist(path).map(|_| ()).map_err(|error| error.error)
}

#[cfg(unix)]
pub(crate) fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

#[cfg(windows)]
pub(crate) fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
}
