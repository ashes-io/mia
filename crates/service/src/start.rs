//! Starting the service, away from whoever wants it.

#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::{
    env,
    fs::{self, File},
    io, mem,
    path::PathBuf,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{io::IsTerminal as _, os::unix::process::CommandExt as _};

use mia_link::{Build, Called};
#[cfg(unix)]
use rustix::process::setsid;

use crate::{Mia, desktop::forget_tokens, shell};

/// How long the service may take until it listens. The login shell has its part of that.
const PATIENCE: Duration = Duration::from_secs(40);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Starts the service if none runs, and returns when it can be reached.
///
/// A program in between does it with [`launch`] and ends then. So the service is nobody's child,
/// and whoever wants it need not take note of its end.
#[cfg(unix)]
pub fn start(mia: &Mia) -> io::Result<()> {
    let mut launcher = mia.command();
    launcher
        .arg("start")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit());
    let launched = launcher.output()?;
    match launched.status.success() {
        true => Ok(()),
        false => Err(io::Error::other(last_line(&launched.stderr))),
    }
}

/// Starts the service if none runs, and returns when it can be reached.
#[cfg(windows)]
pub fn start(mia: &Mia) -> io::Result<()> {
    launch(mia, &Build::of_this_program()?)
}

/// What `mia start` does for [`start`].
#[cfg(unix)]
pub fn launch(mia: &Mia, build: &Build) -> io::Result<()> {
    // Neither the end of a terminal nor that of a window concerns the service.
    let _ = setsid();
    mia_store::create_folder(&mia.run)?;
    // Whoever starts mia in a terminal has the environment of the shell already.
    let in_terminal = io::stdin().is_terminal() || io::stdout().is_terminal();
    let words = log(mia);
    let spawn = || {
        let mut service = mia.command();
        forget_tokens(&mut service);
        service
            .arg(if in_terminal { "serve" } else { "service" })
            .current_dir(env::home_dir().unwrap_or_else(|| "/".into()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&words)?)
            .spawn()
    };
    wait_for_service(mia, build, &words, spawn)
}

#[cfg(windows)]
pub fn launch(mia: &Mia, build: &Build) -> io::Result<()> {
    mia_store::create_folder(&mia.run)?;
    let words = log(mia);
    let spawn = || {
        let mut service = mia.command();
        forget_tokens(&mut service);
        service
            .arg("serve")
            .current_dir(env::home_dir().unwrap_or_else(|| r"C:\".into()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&words)?)
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
    };
    wait_for_service(mia, build, &words, spawn)
}

fn wait_for_service(
    mia: &Mia,
    build: &Build,
    words: &PathBuf,
    spawn: impl Fn() -> io::Result<std::process::Child>,
) -> io::Result<()> {
    let mut service = spawn()?;
    let mut tried_again = false;
    let end = Instant::now() + PATIENCE;
    loop {
        if !matches!(mia_link::call(&mia.run, build)?, Called::Nobody) {
            return Ok(());
        }
        if let Some(status) = service.try_wait()? {
            if !status.success() {
                return Err(io::Error::other(last_line(&fs::read(words)?)));
            }
            if !matches!(mia_link::call(&mia.run, build)?, Called::Nobody) {
                return Ok(());
            }
            // The service it has found has ended in the meantime.
            if !mem::replace(&mut tried_again, true) {
                service = spawn()?;
            }
        }
        if Instant::now() > end {
            let words = "Mia's service does not answer";
            return Err(io::Error::new(io::ErrorKind::TimedOut, words));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// The file with what the service writes to its standard error.
pub fn log(mia: &Mia) -> PathBuf {
    mia.run.join("service.log")
}

fn last_line(words: &[u8]) -> String {
    let words = String::from_utf8_lossy(words);
    let last = words.trim().lines().last();
    last.unwrap_or("Mia's service ended at once").to_owned()
}

/// What `mia service` does: becomes the service in the environment that the user's login shell
/// sets up. Returns only why that is not possible.
#[cfg(unix)]
pub fn become_service(mia: &Mia) -> io::Error {
    let mut service = mia.command();
    service.arg("serve");
    // From here on the program has the user's own environment, and so has all that it starts.
    match shell::environment() {
        Ok(environment) => service.env_clear().envs(environment),
        Err(shell) => service.arg(shell),
    };
    forget_tokens(&mut service);
    service.exec()
}

#[cfg(windows)]
pub fn become_service(mia: &Mia) -> io::Error {
    let silent = shell::environment().err();
    match crate::run(mia.clone(), silent) {
        Ok(()) => std::process::exit(0),
        Err(error) => error,
    }
}
