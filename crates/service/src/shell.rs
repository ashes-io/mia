//! The environment that the user's shell sets up. A launcher starts mia without it, and then
//! agents and keys are missing that every terminal has.
//!
//! The login shell runs once, as in a new terminal, and has mia itself tell the environment it
//! ends up with. That goes through a socket which nothing else writes to, so whatever the user's
//! profile says on the way does not matter.

use std::ffi::OsString;

pub type Environment = Vec<(OsString, OsString)>;

#[cfg(unix)]
mod unix {
    use std::{
        env,
        ffi::{OsStr, OsString},
        io::{self, Read as _, Write as _},
        net::Shutdown,
        os::{
            fd::{AsFd as _, OwnedFd},
            unix::{ffi::OsStrExt as _, net::UnixStream, process::CommandExt as _},
        },
        path::Path,
        process::{Child, Command, ExitCode, Stdio},
        thread,
        time::{Duration, Instant},
    };

    use rustix::process::{Pid, Signal, kill_process_group, setsid};

    use super::Environment;

    /// How long the user's profile may take.
    const LIMIT: Duration = Duration::from_secs(10);

    /// Variables that describe the shell itself.
    const ITS_OWN: [&str; 4] = ["_", "SHLVL", "PWD", "OLDPWD"];

    /// The environment that mia and all it starts are to have. Fails with the name of the shell if
    /// that has not told it.
    pub fn environment() -> Result<Environment, String> {
        let own = || env::vars_os().collect::<Environment>();
        // The system names the user's login shell there.
        let Some(shell) = env::var_os("SHELL").filter(|shell| !shell.is_empty()) else {
            return Ok(own());
        };
        match ask(Path::new(&shell)) {
            Ok(mut told) => {
                told.retain(|(name, _)| !is_its_own(name));
                told.extend(own().into_iter().filter(|(name, _)| is_its_own(name)));
                Ok(told)
            }
            Err(error) => {
                let shell = shell.to_string_lossy().into_owned();
                eprintln!("Mia goes on without the environment of {shell}: {error}");
                Err(shell)
            }
        }
    }

    fn is_its_own(name: &OsStr) -> bool {
        ITS_OWN.iter().any(|own| name == *own)
    }

    fn ask(shell: &Path) -> io::Result<Environment> {
        let mia = env::current_exe()?;
        let (mut here, there) = UnixStream::pair()?;
        // A profile that wants to read something finds that there is nothing.
        here.shutdown(Shutdown::Write)?;
        let mut asked = Command::new(&mia)
            .arg("ask")
            .arg(shell)
            .stdin(OwnedFd::from(there))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let end = Instant::now() + LIMIT;
        here.set_read_timeout(Some(LIMIT))?;
        let mut told = Vec::new();
        let heard = here.read_to_end(&mut told);
        if heard.is_err() {
            // Before the shell itself, because its group is gone with it.
            let _ = kill_process_group(Pid::from_child(&asked), Signal::KILL);
        }
        leave(&mut asked, end)?;
        match heard {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                Err(io::Error::new(io::ErrorKind::TimedOut, "it takes too long"))
            }
            Err(error) => Err(error),
            // Every variable ends with a zero, and there is at least one.
            Ok(_) if !told.ends_with(b"\0") => Err(io::Error::other("it does not get to the end")),
            Ok(_) => Ok(parse(&told)),
        }
    }

    /// Lets the shell end by itself, and what it has left in the background go on: that may well be
    /// an agent for keys which the environment names.
    fn leave(shell: &mut Child, end: Instant) -> io::Result<()> {
        while shell.try_wait()?.is_none() {
            if Instant::now() > end {
                shell.kill()?;
                shell.wait()?;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }

    fn parse(told: &[u8]) -> Environment {
        let owned = |bytes: &[u8]| OsStr::from_bytes(bytes).to_owned();
        let variables = told.split(|byte| *byte == 0);
        let pair = |variable: &[u8]| {
            let equals = variable.iter().position(|byte| *byte == b'=')?;
            Some((owned(&variable[..equals]), owned(&variable[equals + 1..])))
        };
        variables.filter_map(pair).collect()
    }

    /// What `mia ask` does: becomes the user's shell, as a new terminal would start it.
    ///
    /// It has a session of its own, because an interactive shell takes hold of its terminal, and
    /// some desktops are started from one.
    pub fn become_shell(shell: &str) -> ExitCode {
        let _ = setsid();
        let tell = || {
            let mia = env::current_exe()
                .ok()?
                .into_os_string()
                .into_string()
                .ok()?;
            Some(format!("{} tell", shlex::try_quote(&mia).ok()?))
        };
        let Some(tell) = tell() else {
            return ExitCode::FAILURE;
        };
        let name = Path::new(shell).file_name().unwrap_or_default();
        // The dash is how every shell learns that it is a login shell.
        let mut login = OsString::from("-");
        login.push(name);
        let error = Command::new(shell)
            .arg0(login)
            .args(["-i", "-c", &tell])
            .exec();
        eprintln!("{shell}: {error}");
        ExitCode::FAILURE
    }

    /// What `mia tell` does at the end of the profile: tells mia the environment.
    pub fn tell() -> ExitCode {
        let tell = || -> io::Result<()> {
            let mut mia = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
            let mut told = Vec::new();
            for (name, value) in env::vars_os() {
                told.extend([name.as_bytes(), b"=", value.as_bytes(), b"\0"].concat());
            }
            mia.write_all(&told)?;
            // Something that the profile has started may keep the socket open.
            mia.shutdown(Shutdown::Write)
        };
        match tell() {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{env, process::ExitCode};

    use super::Environment;

    pub fn environment() -> Result<Environment, String> {
        Ok(env::vars_os().collect())
    }

    pub fn become_shell(_shell: &str) -> ExitCode {
        ExitCode::FAILURE
    }

    pub fn tell() -> ExitCode {
        ExitCode::FAILURE
    }
}

#[cfg(unix)]
pub use unix::{become_shell, environment, tell};
#[cfg(windows)]
pub use windows::{become_shell, environment, tell};
