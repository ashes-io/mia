use std::{
    fs::{self, File},
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig},
};
use zip::ZipArchive;

use crate::{NoBrowser, Program, Source, events::lock, run::spawn};

/// Google's list of the versions of Chrome for Testing.
const INDEX: &str = "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";

/// What Google calls this kind of machine.
const PLATFORM: &str = if cfg!(windows) {
    "win64"
} else if cfg!(target_arch = "aarch64") {
    "linux-arm64"
} else {
    "linux64"
};

/// How long the server may be silent.
const SILENCE: Duration = Duration::from_secs(30);

/// Which browser mia uses: the one the user has chosen, else one that is installed, else a copy
/// of Chrome for Testing that mia has downloaded.
pub struct Programs {
    /// Where the copies are, each in a folder with the name of its version.
    folder: PathBuf,
    chosen: Mutex<Option<PathBuf>>,
    index: Mutex<String>,
}

/// How far a download is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fetched {
    /// This many of all bytes are here.
    Part { bytes: u64, total: u64 },
    /// All of them are here and are being unpacked.
    Unpacking,
    /// It is over. The program is the newest copy, ready to be used.
    Done(Result<Program, DownloadError>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum DownloadError {
    #[error("the download failed: {0}")]
    Unreachable(String),
    #[error("Chrome for Testing is not made for this kind of machine")]
    NotOffered,
    #[error("the download could not be stored: {0}")]
    Storage(String),
}

/// A download under way. Dropping it ends the download and leaves nothing behind.
#[must_use]
pub struct Fetch {
    agent: Agent,
    dropped: Arc<AtomicBool>,
}

/// The numbers of a version, by which versions can be compared.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version(Vec<u32>);

/// What Google offers for this machine.
struct Offer {
    version: Version,
    address: String,
}

impl Programs {
    pub(crate) fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            chosen: Mutex::default(),
            index: Mutex::new(INDEX.to_owned()),
        }
    }

    /// Uses this program from the next start of the browser on, or searches for one again.
    pub fn choose(&self, program: Option<PathBuf>) {
        *lock(&self.chosen) = program;
    }

    /// Downloads from a mirror, whose list of versions is at this address, or from Google again.
    pub fn use_mirror(&self, index: Option<String>) {
        *lock(&self.index) = index.unwrap_or_else(|| INDEX.to_owned());
    }

    /// The browser that would be used now.
    pub fn find(&self) -> Result<Program, NoBrowser> {
        if let Some(path) = lock(&self.chosen).clone() {
            return if path.is_file() {
                Ok(Program {
                    path,
                    source: Source::Chosen,
                })
            } else {
                Err(NoBrowser::ChosenMissing(path))
            };
        }
        Program::installed()
            .or_else(|| Some(copy(&self.folder, self.versions().pop()?)))
            .ok_or_else(Program::not_found)
    }

    /// Downloads the newest Chrome for Testing, about 200 MB, and tells how far it is. It takes
    /// the place of an older copy when the browser starts next. Only one download can run at a
    /// time.
    pub fn download(&self, mut tell: impl FnMut(Fetched) + Send + 'static) -> Fetch {
        let (folder, index) = (self.folder.clone(), lock(&self.index).clone());
        let fetch = Fetch {
            agent: agent(&index),
            dropped: Arc::default(),
        };
        let (agent, dropped) = (fetch.agent.clone(), fetch.dropped.clone());
        spawn("browser download", move || {
            let incoming = folder.join("incoming");
            let mut tell = |fetched| {
                if !dropped.load(Ordering::Relaxed) {
                    tell(fetched);
                }
            };
            // What is left of an interrupted download is of no use.
            let _ = fs::remove_dir_all(&incoming);
            let done = offer(&agent, &index).and_then(|offer| {
                fetch_to(&agent, &offer, &incoming, &mut tell)?;
                let place = folder.join(offer.version.to_string());
                let _ = fs::remove_dir_all(&place);
                fs::rename(&incoming, &place)?;
                Ok(copy(&folder, offer.version))
            });
            let _ = fs::remove_dir_all(&incoming);
            tell(Fetched::Done(done));
        });
        fetch
    }

    /// Asks whether there is a newer version than that of the downloaded copy, and which.
    pub fn check(
        &self,
        reply: impl FnOnce(Result<Option<String>, DownloadError>) + Send + 'static,
    ) {
        let (newest, index) = (self.versions().pop(), lock(&self.index).clone());
        spawn("browser update", move || {
            let offered = offer(&agent(&index), &index).map(|offer| offer.version);
            reply(offered.map(|offered| {
                let is_newer = newest.is_some_and(|newest| newest < offered);
                is_newer.then(|| offered.to_string())
            }));
        });
    }

    /// Deletes all downloaded copies but the newest. None may be running.
    pub(crate) fn tidy(&self) {
        let mut versions = self.versions();
        versions.pop();
        for version in versions {
            let _ = fs::remove_dir_all(self.folder.join(version.to_string()));
        }
    }

    /// The versions of the downloaded copies, the newest last.
    fn versions(&self) -> Vec<Version> {
        let folders = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let names = folders.filter_map(|folder| folder.file_name().into_string().ok());
        let mut versions: Vec<_> = names.filter_map(|name| Version::read(&name)).collect();
        versions.sort();
        versions
    }
}

impl Drop for Fetch {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Relaxed);
        self.agent.clone().shutdown();
    }
}

impl Version {
    fn read(text: &str) -> Option<Self> {
        let numbers = text.split('.').map(|number| number.parse().ok());
        numbers.collect::<Option<_>>().map(Self)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let numbers: Vec<_> = self.0.iter().map(u32::to_string).collect();
        f.write_str(&numbers.join("."))
    }
}

/// The downloaded copy of this version.
fn copy(folder: &Path, version: Version) -> Program {
    let binary = if cfg!(windows) {
        "chrome.exe"
    } else {
        "chrome"
    };
    let version = version.to_string();
    Program {
        path: folder
            .join(&version)
            .join(format!("chrome-{PLATFORM}/{binary}")),
        source: Source::Downloaded { version },
    }
}

/// A client for this list and all that it leads to. What comes of a list that nobody on the way
/// could change must not be open to them either, because it is run as a program.
fn agent(index: &str) -> Agent {
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier);
    Agent::config_builder()
        .https_only(index.starts_with("https://"))
        .user_agent(concat!("mia/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(SILENCE))
        .timeout_recv_response(Some(SILENCE))
        .tls_config(tls.build())
        .build()
        .into()
}

/// Reads what is offered from the list of versions.
fn offer(agent: &Agent, index: &str) -> Result<Offer, DownloadError> {
    #[derive(Deserialize)]
    struct Index {
        channels: Channels,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Channels {
        stable: Channel,
    }

    #[derive(Deserialize)]
    struct Channel {
        version: String,
        downloads: Downloads,
    }

    #[derive(Deserialize)]
    struct Downloads {
        chrome: Vec<Download>,
    }

    #[derive(Deserialize)]
    struct Download {
        platform: String,
        url: String,
    }

    let mut answer = agent.get(index).call()?;
    let list = answer.body_mut().read_to_vec()?;
    let list: Index = serde_json::from_slice(&list)
        .map_err(|error| DownloadError::Unreachable(error.to_string()))?;
    let Channel { version, downloads } = list.channels.stable;
    let mut downloads = downloads.chrome.into_iter();
    let download = downloads.find(|download| download.platform == PLATFORM);
    let (version, download) = Version::read(&version)
        .zip(download)
        .ok_or(DownloadError::NotOffered)?;
    Ok(Offer {
        version,
        address: download.url,
    })
}

/// Downloads and unpacks what is offered into an empty folder.
fn fetch_to(
    agent: &Agent,
    offer: &Offer,
    folder: &Path,
    tell: &mut impl FnMut(Fetched),
) -> Result<(), DownloadError> {
    fs::create_dir_all(folder)?;
    let answer = agent.get(&offer.address).call()?;
    let total = answer.body().content_length().unwrap_or_default();
    let mut body = answer.into_body().into_reader();
    let mut archive = File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(folder.join("archive"))?;
    let (mut bytes, mut told) = (0, 0);
    let mut part = vec![0; 1 << 16];
    loop {
        let read = body
            .read(&mut part)
            .map_err(|error| DownloadError::Unreachable(error.to_string()))?;
        if read == 0 {
            break;
        }
        archive.write_all(&part[..read])?;
        bytes += read as u64;
        // A hundredth is as fine as anyone can see.
        if (bytes - told) * 100 >= total {
            told = bytes;
            tell(Fetched::Part { bytes, total });
        }
    }
    tell(Fetched::Unpacking);
    let mut archive = ZipArchive::new(archive).map_err(io::Error::from)?;
    archive.extract(folder).map_err(io::Error::from)?;
    fs::remove_file(folder.join("archive"))?;
    Ok(())
}

impl From<ureq::Error> for DownloadError {
    fn from(error: ureq::Error) -> Self {
        Self::Unreachable(error.to_string())
    }
}

impl From<io::Error> for DownloadError {
    fn from(error: io::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_of_an_encrypted_list_is_encrypted_too() {
        let agent = agent("https://example.com/versions.json");
        let refused = agent.get("http://127.0.0.1:9/chrome.zip").call();
        let is_refused = matches!(refused, Err(ureq::Error::RequireHttpsOnly(_)));
        assert!(is_refused, "{refused:?}");
    }
}
