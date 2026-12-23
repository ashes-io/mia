//! Finds a Chromium-family browser and starts it with a private profile.

use std::{
    io::{PipeReader, PipeWriter},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};

use tokio::process::{Child, Command};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("no Chromium-based browser found; looked at: {}", .looked.join(", "))]
    Missing { looked: Vec<String> },
    #[error("could not start {path}: {source}")]
    Start {
        path: PathBuf,
        source: std::io::Error,
    },
}

/// Names the distributions install under, newest channel last.
const INSTALLED: [&str; 7] = [
    "google-chrome-stable",
    "google-chrome",
    "chromium",
    "chromium-browser",
    "microsoft-edge-stable",
    "brave-browser",
    "vivaldi-stable",
];

/// An explicit choice wins, then an installed browser, then the copy mia downloaded.
pub fn find(
    chosen: Option<&Path>,
    search_path: &str,
    downloaded: &Path,
) -> Result<PathBuf, EngineError> {
    let installed = INSTALLED
        .iter()
        .flat_map(|name| std::env::split_paths(search_path).map(move |dir| dir.join(name)));
    let candidates: Vec<PathBuf> = match chosen {
        Some(path) => vec![path.to_owned()],
        None => installed.chain([downloaded.to_owned()]).collect(),
    };
    candidates
        .iter()
        .find(|path| path.is_file())
        .cloned()
        .ok_or_else(|| EngineError::Missing {
            looked: candidates
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
        })
}

/// Where a browser's pages are drawn.
#[derive(Clone)]
pub enum Drawing {
    /// Nowhere; pictures of a page of this size are asked for over the protocol.
    Captured { width: u32, height: u32 },
    /// On the Wayland display at this socket.
    Display(PathBuf),
}

pub struct Launch<'a> {
    pub path: &'a Path,
    pub profile: &'a Path,
    pub drawing: &'a Drawing,
    pub extra: &'a [String],
}

/// Starts the browser with the protocol on descriptors 3 and 4.
pub fn start(launch: Launch<'_>) -> Result<(Child, PipeWriter, PipeReader), EngineError> {
    let failed = |source| EngineError::Start {
        path: launch.path.to_owned(),
        source,
    };
    let (child_reads, we_write) = std::io::pipe().map_err(failed)?;
    let (we_read, child_writes) = std::io::pipe().map_err(failed)?;
    let log = std::fs::File::create(launch.profile.join("browser.log")).map_err(failed)?;
    let mut command = Command::new(launch.path);
    command
        .arg("--remote-debugging-pipe")
        .arg(format!("--user-data-dir={}", launch.profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-component-extensions-with-background-pages",
            "--disable-sync",
            "--password-store=basic",
            "--disable-features=Translate,MediaRouter",
            "--no-startup-window",
            // Without this the browser silently drops clicks that arrive before a page's first picture.
            "--allow-pre-commit-input",
        ])
        .args(launch.extra)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log)
        .kill_on_drop(true);
    match launch.drawing {
        Drawing::Captured { .. } => {
            command.arg("--headless=new");
        }
        // Without a graphics processor in use, pictures arrive in shared memory on every machine.
        Drawing::Display(socket) => {
            command
                .args(["--ozone-platform=wayland", "--disable-gpu"])
                .env("WAYLAND_DISPLAY", socket);
        }
    }
    let (reads, writes) = (child_reads.as_raw_fd(), child_writes.as_raw_fd());
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(move || {
            // Move both clear of 3 and 4 first, so neither dup2 overwrites the other's source.
            let high_reads = libc::fcntl(reads, libc::F_DUPFD, 10);
            let high_writes = libc::fcntl(writes, libc::F_DUPFD, 10);
            for (from, to) in [(high_reads, 3), (high_writes, 4)] {
                if from < 0 || libc::dup2(from, to) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                libc::close(from);
            }
            // A core dump of a page holds what the user typed, and writing one delays the crash report
            // by minutes. The kernel skips the dump helper only for a limit of exactly one byte.
            let no_dump = libc::rlimit {
                rlim_cur: 1,
                rlim_max: 1,
            };
            if libc::setrlimit(libc::RLIMIT_CORE, &no_dump) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn().map_err(failed)?;
    Ok((child, we_write, we_read))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_engine_names_every_place_searched() {
        let error = find(None, "/nowhere", Path::new("/also/nowhere")).unwrap_err();
        let EngineError::Missing { looked } = error else {
            panic!("{error}")
        };
        assert_eq!(looked.len(), INSTALLED.len() + 1);
    }

    #[test]
    fn an_explicit_choice_is_not_replaced_by_an_installed_browser() {
        let error = find(
            Some(Path::new("/chosen")),
            "/usr/bin:/bin",
            Path::new("/bin/sh"),
        )
        .unwrap_err();
        assert!(matches!(error, EngineError::Missing { looked } if looked == ["/chosen"]));
    }
}
