//! Runs a program of the user's so that it can be canceled together with all it has started.

use std::{
    io,
    os::unix::process::CommandExt as _,
    process::{Command, ExitStatus},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use mia_domain::Cancel;
use rustix::{
    io::retry_on_intr,
    process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid},
};

/// Runs a program to its end, or until the job is canceled: then it is asked to end, and `None`
/// says that it did not get done.
///
/// What it has left behind in the background goes on, unless it was canceled. Such a process may
/// hold on to pipes for as long as it likes, so give the program files.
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
