use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};
#[cfg(unix)]
use std::{
    fs::{DirBuilder, File},
    os::unix::fs::DirBuilderExt as _,
};

use jiff::Timestamp;
use mia_domain::{BotFile, Space, Written};
use tempfile::NamedTempFile;

/// What a bot remembers in one space, as Markdown files: `MEMORY.md` and `memory/<topic>.md`. Its
/// identity, `IDENTITY.md`, is the same file in all spaces, in the folder of the one without a
/// project. The user and the bot may change them at any time, so every call looks at what is
/// there now.
#[derive(Clone, Debug)]
pub struct SpaceFolder {
    path: PathBuf,
    identity: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum BotFileError {
    #[error("the file has changed since it was read")]
    Changed,
    #[error("the file is not UTF-8 text")]
    NotText,
    #[error("`{0}` cannot be the name of a topic")]
    TopicName(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl SpaceFolder {
    /// `data` is mia's own folder.
    pub(crate) fn open(data: &Path, space: Space) -> io::Result<Self> {
        let bot = data.join("bots").join(space.bot.to_string());
        let identity = bot.join("IDENTITY.md");
        // The agent in the space without a project works in the folder of the bot, so what
        // belongs to projects is elsewhere.
        let path = space.project.map_or(bot, |project| {
            data.join("spaces")
                .join(project.to_string())
                .join(space.bot.to_string())
        });
        create_folder(&path.join("memory"))?;
        Ok(Self { path, identity })
    }

    /// Where the bot works in this space, and what it may change there.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The text of a file, or `None` if there is no such file.
    pub fn read(&self, file: &BotFile) -> Result<Option<String>, BotFileError> {
        match read_bytes(&self.locate(file)?) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| BotFileError::NotText),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// All files there are.
    pub fn files(&self) -> Result<BTreeMap<BotFile, Written>, BotFileError> {
        let topics = self.topics()?.into_iter().map(BotFile::Topic);
        let mut files = BTreeMap::new();
        for file in [BotFile::Identity, BotFile::Memory]
            .into_iter()
            .chain(topics)
        {
            if let Some(text) = self.read(&file)? {
                let changed_at = self.locate(&file)?.metadata()?.modified().ok();
                let changed_at = changed_at.and_then(|time| Timestamp::try_from(time).ok());
                files.insert(file, Written { text, changed_at });
            }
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
        if self.read(file)?.as_deref() != seen {
            return Err(BotFileError::Changed);
        }
        let path = self.locate(file)?;
        // What the user has replaced by a link stays one.
        let path = path.canonicalize().unwrap_or(path);
        let folder = path.parent().unwrap_or(&self.path);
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

    /// The names of all topics in the memory, sorted.
    pub fn topics(&self) -> io::Result<Vec<String>> {
        let entries = match self.path.join("memory").read_dir() {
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

    fn locate(&self, file: &BotFile) -> Result<PathBuf, BotFileError> {
        Ok(match file {
            BotFile::Identity => self.identity.clone(),
            BotFile::Memory => self.path.join("MEMORY.md"),
            BotFile::Topic(topic) if is_topic(topic) => {
                self.path.join("memory").join(format!("{topic}.md"))
            }
            BotFile::Topic(topic) => return Err(BotFileError::TopicName(topic.clone())),
        })
    }
}

/// Whether this names a visible file in the memory itself.
fn is_topic(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains('/')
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
