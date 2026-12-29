//! Runs a program of the user's so that it can be canceled together with all it has started.

#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::{
    io,
    process::{Command, ExitStatus},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use mia_domain::Cancel;
#[cfg(unix)]
use rustix::{
    io::retry_on_intr,
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid},
};

/// Runs a program to its end, or until the job is canceled: then it is asked to end, and `None`
/// says that it did not get done.
///
/// What it has left behind in the background goes on, unless it was canceled. Such a process may
/// hold on to pipes for as long as it likes, so give the program files.
#[cfg(unix)]
pub fn run(command: &mut Command, cancel: &Cancel) -> io::Result<Option<ExitStatus>> {
    if cancel.is_canceled() {
        return Ok(None);
    }
    let mut child = command.process_group(0).spawn()?;
    let program = Pid::from_child(&child);
    // Until the program is reaped below, its id cannot pass to another one.
    let running = Arc::new(Mutex::new(true));
    cancel.on_cancel({
        let running = running.clone();
        move || {
            if *lock(&running) {
                let _ = kill_process_group(program, Signal::TERM);
            }
        }
    });
    let ended = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
    let waited = retry_on_intr(|| waitid(WaitId::Pid(program), ended));
    *lock(&running) = false;
    let canceled = cancel.is_canceled();
    if canceled {
        // Whatever the program has started and not taken along.
        let _ = kill_process_group(program, Signal::KILL);
    }
    waited?;
    let status = child.wait()?;
    Ok((!canceled || status.success()).then_some(status))
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Runs a program to its end, or until the job is canceled: then it and its process tree are
/// ended, and `None` says that it did not get done.
#[cfg(windows)]
pub fn run(command: &mut Command, cancel: &Cancel) -> io::Result<Option<ExitStatus>> {
    use std::os::windows::process::CommandExt as _;

    if cancel.is_canceled() {
        return Ok(None);
    }
    let mut child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
    let pid = child.id();
    // Until `child` is dropped below, Windows keeps its process handle open so `pid` cannot pass
    // to another process.
    let running = Arc::new(Mutex::new(true));
    cancel.on_cancel({
        let running = running.clone();
        move || {
            let mut active = lock(&running);
            if std::mem::replace(&mut *active, false) {
                kill_tree(pid);
            }
        }
    });
    let waited = child.wait();
    let was_running = std::mem::replace(&mut *lock(&running), false);
    let canceled = cancel.is_canceled();
    if canceled && was_running {
        kill_tree(pid);
    }
    let status = waited?;
    Ok((!canceled || status.success()).then_some(status))
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    use std::os::windows::process::CommandExt as _;

    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process::Stdio, thread, time::Duration};

    use super::*;

    #[test]
    #[ignore = "started by another test"]
    fn sleep_until_canceled() {
        if let Some(ready) = env::var_os("MIA_PROGRAM_TEST_READY") {
            let _ = fs::write(ready, "1");
        }
        thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn runs_to_completion_and_stops_when_canceled() {
        let mut quick = Command::new(env::current_exe().unwrap());
        quick
            .arg("--list")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let status = run(&mut quick, &Cancel::new()).unwrap().unwrap();
        assert!(status.success());

        let already = Cancel::new();
        already.cancel();
        let mut skipped = Command::new(env::current_exe().unwrap());
        assert_eq!(run(&mut skipped, &already).unwrap(), None);

        let ready = env::temp_dir().join(format!("mia-program-ready-{}", std::process::id()));
        let _ = fs::remove_file(&ready);
        let cancel = Cancel::new();
        let stopper = cancel.clone();
        let watch = ready.clone();
        thread::spawn(move || {
            while !watch.exists() {
                thread::sleep(Duration::from_millis(5));
            }
            let _ = fs::remove_file(&watch);
            stopper.cancel();
        });
        let mut slow = Command::new(env::current_exe().unwrap());
        slow.args(["--ignored", "--exact", "tests::sleep_until_canceled"])
            .env("MIA_PROGRAM_TEST_READY", &ready)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        assert_eq!(run(&mut slow, &cancel).unwrap(), None);
    }
}
