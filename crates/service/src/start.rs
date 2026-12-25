//! Starting the service, away from whoever wants it.

use std::{
    env,
    fs::{self, File},
    io::{self, IsTerminal as _},
    mem,
    os::unix::process::CommandExt as _,
    path::PathBuf,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

use mia_link::{Build, Called};
use rustix::process::setsid;

use crate::{Mia, desktop::forget_tokens, shell};

/// How long the service may take until it listens. The login shell has its part of that.
const PATIENCE: Duration = Duration::from_secs(40);

/// Starts the service if none runs, and returns when it can be reached.
///
/// A program in between does it with [`launch`] and ends then. So the service is nobody's child,
/// and whoever wants it need not take note of its end.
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

/// What `mia start` does for [`start`].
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
    let mut service = spawn()?;
    let mut tried_again = false;
    let end = Instant::now() + PATIENCE;
    loop {
        if !matches!(mia_link::call(&mia.run, build)?, Called::Nobody) {
            return Ok(());
        }
        if let Some(status) = service.try_wait()? {
            if !status.success() {
                return Err(io::Error::other(last_line(&fs::read(&words)?)));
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
            let words = "mia's service does not answer";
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
    last.unwrap_or("mia's service ended at once").to_owned()
}

/// What `mia service` does: becomes the service in the environment that the user's login shell
/// sets up. Returns only why that is not possible.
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
