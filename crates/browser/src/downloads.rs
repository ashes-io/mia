//! Files that pages gave the browser to keep.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use mia_domain::SessionId;
use serde_json::{Value, json};

use crate::{events::lock, protocol::Progress};

/// The downloads of all sessions, from the first byte until the session ends.
pub struct Downloads {
    folder: PathBuf,
    all: Mutex<Vec<Download>>,
}

struct Download {
    /// The name the file has until it is complete.
    guid: String,
    owner: SessionId,
    address: String,
    /// The name the page wants it to have.
    name: String,
    progress: Progress,
    received: u64,
    /// Where the complete file is.
    path: Option<PathBuf>,
}

impl Downloads {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            all: Mutex::default(),
        }
    }

    /// Where the browser puts files until they are complete.
    pub fn incoming(&self) -> PathBuf {
        self.folder.join("incoming")
    }

    /// Starts anew after an earlier run of the browser, which left nothing that can be finished.
    pub fn prepare(&self) -> io::Result<()> {
        // There may be none.
        let _ = fs::remove_dir_all(self.incoming());
        let _ = fs::remove_dir_all(self.uploads());
        fs::create_dir_all(self.incoming())
    }

    fn uploads(&self) -> PathBuf {
        self.folder.join("uploads")
    }

    /// Keeps a file that a window on another computer has chosen for a page, under its own name.
    pub fn keep_upload(&self, name: &str, content: &[u8]) -> io::Result<PathBuf> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = self.uploads().join(n.to_string());
        fs::create_dir_all(&folder)?;
        let path = folder.join(safe(name));
        fs::write(&path, content)?;
        Ok(path)
    }

    /// Reads a completed download of `session`, refusing anything else.
    pub fn read_completed(&self, session: SessionId, path: &Path) -> io::Result<Vec<u8>> {
        let is_known = lock(&self.all).iter().any(|download| {
            download.owner == session
                && download.progress == Progress::Completed
                && download.path.as_deref() == Some(path)
        });
        if !is_known {
            return Err(io::ErrorKind::NotFound.into());
        }
        fs::read(path)
    }

    pub fn began(&self, owner: SessionId, guid: String, address: String, name: String) {
        lock(&self.all).push(Download {
            guid,
            owner,
            address,
            name,
            progress: Progress::Running,
            received: 0,
            path: None,
        });
    }

    /// Takes in how far a download is. Returns whose file this has completed, and where it is.
    pub fn progress(
        &self,
        guid: &str,
        received: u64,
        progress: Progress,
    ) -> Option<(SessionId, PathBuf)> {
        let mut all = lock(&self.all);
        let download = all.iter_mut().find(|download| download.guid == guid)?;
        download.received = received;
        download.progress = progress;
        if progress != Progress::Completed {
            return None;
        }
        let folder = self.of_session(download.owner);
        match put_away(&self.incoming().join(guid), &folder, &download.name) {
            Ok(path) => {
                download.path = Some(path.clone());
                Some((download.owner, path))
            }
            Err(_) => {
                download.progress = Progress::Canceled;
                None
            }
        }
    }

    /// Describes the downloads of a session to its agent.
    pub fn describe(&self, session: SessionId) -> Value {
        let all = lock(&self.all);
        let own = all.iter().filter(|download| download.owner == session);
        own.map(|download| {
            json!({
                "address": download.address,
                "untrusted_name": download.name,
                "state": download.progress,
                "bytes": download.received,
                "file": download.path,
            })
        })
        .collect()
    }

    /// Deletes the downloads of a session.
    pub fn delete(&self, session: SessionId) {
        lock(&self.all).retain(|download| download.owner != session);
        // There may be none.
        let _ = fs::remove_dir_all(self.of_session(session));
    }

    fn of_session(&self, session: SessionId) -> PathBuf {
        self.folder.join(session.to_string())
    }
}

/// Moves a complete file to the others of its session, under a name that is free there.
fn put_away(file: &Path, folder: &Path, name: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let name = safe(name);
    let (stem, ending) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name.as_str(), ""),
    };
    let path = (1..)
        .map(|count| match count {
            1 => folder.join(&name),
            _ => folder.join(format!("{stem} ({count}){ending}")),
        })
        .find(|path| !path.exists())
        .expect("one of endlessly many names is free");
    fs::rename(file, &path)?;
    Ok(path)
}

/// The name without anything that could make it lead to another folder or hide it.
fn safe(name: &str) -> String {
    let plain = |char: char| {
        let forbidden = char == '/'
            || char.is_control()
            || cfg!(windows) && matches!(char, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*');
        if forbidden { '_' } else { char }
    };
    let name: String = name.chars().map(plain).take(120).collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() { "download" } else { name }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_cannot_choose_where_a_file_goes() {
        for (wanted, given) in [
            ("报告.csv", "报告.csv"),
            ("../../.bashrc", "_.._.bashrc"),
            ("/etc/passwd", "_etc_passwd"),
            (".hidden", "hidden"),
            ("a\nb", "a_b"),
            ("..", "download"),
            ("", "download"),
        ] {
            assert_eq!(safe(wanted), given);
        }
    }

    #[test]
    fn files_of_the_same_name_lie_side_by_side() {
        let folder = tempfile::tempdir().unwrap();
        let mut names = Vec::new();
        for text in ["one", "two", "three"] {
            let file = folder.path().join("incoming");
            fs::write(&file, text).unwrap();
            let path = put_away(&file, &folder.path().join("kept"), "report.tar.gz").unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
            names.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
        assert_eq!(
            names,
            ["report.tar.gz", "report.tar (2).gz", "report.tar (3).gz"]
        );
    }
}
