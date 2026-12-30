//! Starting the service from a piped caller or directly, without leaking pipe handles.

#[cfg(unix)]
use std::os::unix::fs::MetadataExt as _;
use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use mia_link::{Build, Called, End};
use mia_service::Mia;
use tempfile::TempDir;

const MIA: &str = env!("CARGO_BIN_EXE_mia");

/// Shorter than the service's 20s startup grace period so a leaked pipe handle fails fast.
const PIPE_DEADLINE: Duration = Duration::from_secs(15);

/// How long cleanup waits for the service to close its socket after `quit --now`.
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(10);

struct ServiceGuard {
    _temp: TempDir,
    data: PathBuf,
    run: PathBuf,
}

impl ServiceGuard {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let canonical = fs::canonicalize(&data).unwrap();
        let run = runtime_dir(&canonical);
        Self {
            _temp: temp,
            data,
            run,
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(MIA);
        command.arg("--data").arg(&self.data).args(args);
        command
    }

    fn mia(&self) -> Mia {
        Mia {
            program: PathBuf::from(MIA),
            data: self.data.clone(),
            run: self.run.clone(),
            is_apart: true,
            is_debugged: false,
        }
    }
}

impl Drop for ServiceGuard {
    fn drop(&mut self) {
        let _ = mia_link::end(&self.run, End::Now);
        let _ = Command::new(MIA)
            .arg("--data")
            .arg(&self.data)
            .args(["quit", "--now"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Ok(build) = Build::of_this_program() {
            let end = Instant::now() + SHUTDOWN_DEADLINE;
            while Instant::now() < end {
                match mia_link::call(&self.run, &build) {
                    Ok(Called::Nobody) | Err(_) => break,
                    Ok(Called::Service(_) | Called::Other(_)) => {
                        thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        }
        if !self.run.starts_with(self._temp.path()) {
            let _ = fs::remove_dir_all(&self.run);
        }
    }
}

#[cfg(unix)]
fn runtime_dir(canonical_data: &Path) -> PathBuf {
    let usual = || {
        Some(PathBuf::from(format!(
            "/run/user/{}",
            rustix::process::getuid().as_raw()
        )))
    };
    let runtime = dirs::runtime_dir().or_else(|| usual().filter(|it| it.is_dir()));
    let folder = fs::metadata(canonical_data).unwrap();
    match runtime {
        Some(run) => run
            .join("mia")
            .join(format!("{:x}-{:x}", folder.dev(), folder.ino())),
        None => canonical_data.join("run"),
    }
}

#[cfg(windows)]
fn runtime_dir(canonical_data: &Path) -> PathBuf {
    match dirs::home_dir() {
        Some(home) => home
            .join(".mia")
            .join("run")
            .join(hash_path(canonical_data)),
        None => canonical_data.join("run"),
    }
}

#[cfg(windows)]
fn hash_path(path: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Runs `command` with piped stdout and stderr and reads both streams to EOF, panicking if EOF
/// does not arrive within `timeout`.
fn run_piped_with_timeout(mut command: Command, timeout: Duration) -> (ExitStatus, String, String) {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mia");
    let mut stdout_pipe = child.stdout.take().unwrap();
    let mut stderr_pipe = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let out_tx = tx.clone();
    let out_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        let _ = out_tx.send((true, buf));
    });
    let err_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        let _ = tx.send((false, buf));
    });

    let deadline = Instant::now() + timeout;
    let mut stdout = None;
    let mut stderr = None;
    while stdout.is_none() || stderr.is_none() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "timed out after {timeout:?} waiting for stdout/stderr EOF \
                 (pipe handle inherited by detached service)"
            );
        }
        match rx.recv_timeout(remaining) {
            Ok((true, buf)) => stdout = Some(buf),
            Ok((false, buf)) => stderr = Some(buf),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().expect("wait for mia");
    let _ = out_thread.join();
    let _ = err_thread.join();
    (
        status,
        String::from_utf8_lossy(&stdout.unwrap_or_default()).into_owned(),
        String::from_utf8_lossy(&stderr.unwrap_or_default()).into_owned(),
    )
}

#[test]
fn piped_start_returns_promptly_while_service_stays_alive() {
    let guard = ServiceGuard::new();
    let (status, _, stderr) = run_piped_with_timeout(guard.command(&["start"]), PIPE_DEADLINE);
    assert!(status.success(), "mia start failed: {stderr}");

    let build = Build::of_this_program().unwrap();
    assert!(
        !matches!(mia_link::call(&guard.run, &build).unwrap(), Called::Nobody),
        "service should still be listening after `mia start` exits"
    );

    let (status, stdout, stderr) =
        run_piped_with_timeout(guard.command(&["devices"]), PIPE_DEADLINE);
    assert!(status.success(), "mia devices failed: {stderr}");
    assert!(stdout.contains("remote access: off"), "{stdout}");
}

#[test]
fn piped_devices_on_returns_promptly_while_service_stays_alive() {
    let guard = ServiceGuard::new();
    let (status, stdout, stderr) = run_piped_with_timeout(
        guard.command(&["devices", "on", "--proxy", "--port", "0"]),
        PIPE_DEADLINE,
    );
    assert!(status.success(), "mia devices on failed: {stderr}");
    assert!(stdout.contains("remote access: on (proxy)"), "{stdout}");

    let build = Build::of_this_program().unwrap();
    assert!(
        !matches!(mia_link::call(&guard.run, &build).unwrap(), Called::Nobody),
        "service should remain alive after `mia devices on` closes its pipes"
    );

    let (status, stdout, stderr) =
        run_piped_with_timeout(guard.command(&["devices"]), PIPE_DEADLINE);
    assert!(status.success(), "mia devices failed: {stderr}");
    assert!(stdout.contains("remote access: on (proxy)"), "{stdout}");
}

#[test]
fn direct_service_start_reaches_service_without_hanging() {
    let guard = ServiceGuard::new();
    let mia = guard.mia();
    let begun = Instant::now();
    mia_service::start(&mia).expect("mia_service::start should launch the service");
    assert!(
        begun.elapsed() < PIPE_DEADLINE,
        "mia_service::start took {:?}, exceeding {:?}",
        begun.elapsed(),
        PIPE_DEADLINE
    );

    let build = Build::of_this_program().unwrap();
    assert!(
        !matches!(mia_link::call(&guard.run, &build).unwrap(), Called::Nobody),
        "service should be reachable immediately after mia_service::start"
    );

    let (status, stdout, stderr) =
        run_piped_with_timeout(guard.command(&["devices"]), PIPE_DEADLINE);
    assert!(status.success(), "mia devices failed: {stderr}");
    assert!(stdout.contains("remote access: off"), "{stdout}");
}
