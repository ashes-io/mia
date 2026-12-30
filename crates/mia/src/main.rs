//! mia: the commands by which people, desktops, agents and mia itself start it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod complaint;
mod debug;
mod login;
mod remote;
#[cfg(unix)]
mod startup;
mod window;

#[cfg(unix)]
use std::os::unix::{fs::MetadataExt as _, process::CommandExt as _};
#[cfg(windows)]
use std::os::windows::process::CommandExt as _;
use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io, iter, mem,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    thread,
    time::Duration,
};

use complaint::Complaint;
use mia_bridge::Debugging;
use mia_language::Language;
use mia_link::{Build, Called, Caller, End};
use mia_service::{Call, Desktop, Mia, Reaction, Wish};
#[cfg(unix)]
use rustix::process::{Signal, getuid, set_parent_process_death_signal};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Which mia is meant, and how it is to run.
#[derive(Default)]
struct Options {
    /// Where it keeps its things, unless that is the usual place.
    data: Option<PathBuf>,
    /// Whether other programs may see and use its window.
    debug: bool,
}

impl Options {
    /// Takes them out of the arguments, wherever they stand. `None` if one is not complete.
    fn take(arguments: &mut Vec<OsString>) -> Option<Self> {
        let mut options = Self::default();
        let mut given = mem::take(arguments).into_iter();
        while let Some(argument) = given.next() {
            match argument.to_str() {
                Some("--data") => options.data = Some(given.next()?.into()),
                Some("--debug") => options.debug = true,
                // The rest belongs to another program.
                Some("keep") if arguments.is_empty() => {
                    arguments.push(argument);
                    arguments.extend(given.by_ref());
                }
                _ => arguments.push(argument),
            }
        }
        Some(options)
    }

    /// The mia with this data. Without any it is the user's usual one.
    #[cfg(unix)]
    fn mia(&self) -> Result<Mia, Complaint> {
        // Not every client passes the variable on to its MCP servers.
        let usual = || Some(PathBuf::from(format!("/run/user/{}", getuid().as_raw())));
        let runtime = dirs::runtime_dir().or_else(|| usual().filter(|it| it.is_dir()));
        let (data, run) = resolve_unix(self.data.as_deref(), dirs::home_dir(), runtime)?;
        Ok(Mia {
            program: env::current_exe()?,
            data,
            run,
            is_apart: self.data.is_some(),
            is_debugged: self.debug,
        })
    }

    #[cfg(windows)]
    fn mia(&self) -> Result<Mia, Complaint> {
        let (data, run) = resolve_windows(self.data.as_deref(), dirs::home_dir())?;
        Ok(Mia {
            program: env::current_exe()?,
            data,
            run,
            is_apart: self.data.is_some(),
            is_debugged: self.debug,
        })
    }
}

#[cfg(unix)]
fn resolve_unix(
    custom: Option<&Path>,
    home: Option<PathBuf>,
    runtime: Option<PathBuf>,
) -> Result<(PathBuf, PathBuf), Complaint> {
    let run = runtime.map(|run| run.join("mia"));
    match custom {
        None => {
            let nowhere = || Complaint::other(Language::of_system().no_home_folder());
            let data = home.ok_or_else(nowhere)?.join(".mia");
            let run = run.unwrap_or_else(|| data.join("run"));
            Ok((data, run))
        }
        Some(data) => {
            mia_store::create_folder(data)?;
            let data = fs::canonicalize(data)?;
            let folder = fs::metadata(&data)?;
            let run = match run {
                // The way to a socket has to be short, and that to the data may not be.
                Some(run) => run.join(format!("{:x}-{:x}", folder.dev(), folder.ino())),
                None => data.join("run"),
            };
            Ok((data, run))
        }
    }
}

#[cfg(any(windows, test))]
fn resolve_windows(
    custom: Option<&Path>,
    home: Option<PathBuf>,
) -> Result<(PathBuf, PathBuf), Complaint> {
    let default_root = || home.as_ref().map(|home| home.join(".mia"));
    match custom {
        None => {
            let nowhere = || Complaint::other(Language::of_system().no_home_folder());
            let data = default_root().ok_or_else(nowhere)?;
            let run = data.join("run");
            Ok((data, run))
        }
        Some(data) => {
            mia_store::create_folder(data)?;
            let data = fs::canonicalize(data)?;
            let run = match default_root() {
                Some(root) => root.join("run").join(hash_path(&data)),
                None => data.join("run"),
            };
            Ok((data, run))
        }
    }
}

#[cfg(any(windows, test))]
fn hash_path(path: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(windows)]
fn attach_console_if_needed() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    #[expect(
        unsafe_code,
        reason = "Win32 console attachment for CLI commands in GUI binary"
    )]
    // SAFETY: `GetStdHandle` and `AttachConsole` take integer constants only and only attach to an
    // existing parent console when neither stdout nor stderr was redirected by a pipe.
    unsafe {
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let err = GetStdHandle(STD_ERROR_HANDLE);
        if out.is_null() && err.is_null() {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(unix)]
fn attach_console_if_needed() {}

#[cfg(windows)]
fn disinherit_std_handles() {
    use windows_sys::Win32::{
        Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    #[expect(
        unsafe_code,
        reason = "Win32 handle flag update prevents detached service processes from inheriting caller pipes"
    )]
    // SAFETY: `GetStdHandle` takes standard handle constants, and `SetHandleInformation` is only
    // called on non-null, non-invalid handles to clear `HANDLE_FLAG_INHERIT`.
    unsafe {
        for std_handle in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(std_handle);
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                let _ = SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

#[cfg(unix)]
fn disinherit_std_handles() {}

fn main() -> ExitCode {
    let mut arguments: Vec<OsString> = env::args_os().skip(1).collect();
    let Some(options) = Options::take(&mut arguments) else {
        attach_console_if_needed();
        eprintln!("{}", Language::of_system().usage());
        return ExitCode::FAILURE;
    };
    // No command holds anything that is not text, so what is not can only be a folder.
    let words: Vec<_> = arguments
        .iter()
        .map(|it| it.to_str().unwrap_or(""))
        .collect();
    let mia = || options.mia();
    match words[..] {
        [] => told(mia().and_then(|mia| call(&mia, Wish::Show { folder: None }))),
        ["quit"] => {
            attach_console_if_needed();
            told(mia().and_then(|mia| call(&mia, Wish::Quit)))
        }
        // Whatever is at work is cut off.
        ["quit", "--now"] => {
            attach_console_if_needed();
            told(mia().and_then(|mia| Ok(mia_link::end(&mia.run, End::Now)?)))
        }
        ["service"] => told(mia().and_then(|mia| Err(mia_service::become_service(&mia).into()))),
        ["devices", ..] => {
            attach_console_if_needed();
            explained(mia().and_then(|mia| remote::devices(&mia, &words[1..])))
        }
        ["connect", ..] => {
            attach_console_if_needed();
            explained(mia().and_then(|mia| remote::connect(&mia, &words[1..])))
        }
        ["disconnect", ..] => {
            attach_console_if_needed();
            explained(mia().and_then(|mia| remote::disconnect(&mia, &words[1..])))
        }
        ["env", ..] => {
            attach_console_if_needed();
            explained(mia().and_then(|mia| remote::env_command(&mia, &words[1..])))
        }
        ["mcp"] => mcp(options),
        ["hook", event] if !event.starts_with('-') => mia_bridge::hook(event, false),
        ["hook", "--wait", event] => mia_bridge::hook(event, true),
        ["keep", _, ..] => keep(&arguments[1], &arguments[2..]),
        ["ask", shell] => mia_service::become_shell(shell),
        ["tell"] => mia_service::tell(),
        [mia_workflow::COMMAND] => mia_workflow::serve(),
        ["start"] => explained(mia().and_then(|mia| launch(&mia))),
        ["serve"] => explained(mia().and_then(|mia| Ok(mia_service::run(mia, None)?))),
        // This login shell has not told its environment.
        ["serve", silent] => {
            let silent = Some(silent.to_owned());
            explained(mia().and_then(|mia| Ok(mia_service::run(mia, silent)?)))
        }
        ["window", call] => told(mia().and_then(|mia| {
            let call = serde_json::from_str(call)?;
            window::open(mia, call)
        })),
        ["--version"] => {
            attach_console_if_needed();
            println!("mia {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["--help"] => {
            attach_console_if_needed();
            println!("{}", Language::of_system().usage());
            ExitCode::SUCCESS
        }
        [word] if !word.starts_with('-') => {
            let folder = folder(Path::new(&arguments[0])).map(Some);
            told(folder.and_then(|folder| call(&mia()?, Wish::Show { folder })))
        }
        _ => {
            attach_console_if_needed();
            eprintln!("{}", Language::of_system().usage());
            ExitCode::FAILURE
        }
    }
}

/// The system asks it to end when mia has ended, even if mia was killed.
#[cfg(unix)]
fn keep(program: &OsStr, arguments: &[OsString]) -> ExitCode {
    let error = match set_parent_process_death_signal(Some(Signal::TERM)) {
        Ok(()) => Command::new(program).args(arguments).exec(),
        Err(error) => error.into(),
    };
    eprintln!("{}: {error}", program.display());
    ExitCode::FAILURE
}

#[cfg(windows)]
fn keep(program: &OsStr, arguments: &[OsString]) -> ExitCode {
    let status = Command::new(program)
        .args(arguments)
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    match status {
        Ok(status) => status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .map_or(ExitCode::FAILURE, ExitCode::from),
        Err(error) => {
            eprintln!("{}: {error}", program.display());
            ExitCode::FAILURE
        }
    }
}

fn folder(path: &Path) -> Result<PathBuf, Complaint> {
    let folder = fs::canonicalize(path).and_then(|path| match path.is_dir() {
        true => Ok(path),
        false => Err(io::ErrorKind::NotADirectory.into()),
    });
    folder.map_err(|error| Complaint::Other(format!("{}: {error}", path.display())))
}

/// Serves the agent in whose session of mia this was started, or else whoever debugs the mia with
/// this data, or the only one that runs.
fn mcp(options: Options) -> ExitCode {
    let is_one = options.data.is_some();
    // The folder may be there only later, and be another one after that.
    let run = move || options.mia().into_iter().map(|it| it.run);
    if is_one {
        return mia_bridge::debug(move || run().collect());
    }
    mia_bridge::mcp(move || {
        run()
            .flat_map(|run| {
                let others = fs::read_dir(&run).into_iter().flatten().flatten();
                let others: Vec<_> = others.map(|it| it.path()).collect();
                iter::once(run).chain(others)
            })
            .collect()
    })
}

/// Has the service do what the user wants, and opens a window if it takes one.
fn call(mia: &Mia, wish: Wish) -> Result<(), Complaint> {
    if remote::load_active_target(&mia.data)?.is_some() {
        return match wish {
            Wish::Show { .. } | Wish::Follow(_) => {
                let call = Call {
                    wish,
                    desktop: Desktop::here(),
                };
                window::open(mia.clone(), call)
            }
            Wish::Quit => {
                let _ = mia_link::end(&mia.run, End::WhenIdle);
                Ok(())
            }
            Wish::RemoteStatus | Wish::ChangeRemote(_) => Ok(()),
        };
    }
    let build = Build::of_this_program()?;
    let desktop = Desktop::here();
    let call = Call { wish, desktop };
    loop {
        let caller = match mia_link::call(&mia.run, &build)? {
            Called::Service(caller) => caller,
            // There is nothing to end.
            Called::Nobody if call.wish == Wish::Quit => return Ok(()),
            Called::Other(_) if call.wish == Wish::Quit => {
                return Ok(mia_link::end(&mia.run, End::WhenIdle)?);
            }
            Called::Nobody | Called::Other(_)
                if !call.desktop.has_display()
                    && !matches!(call.wish, Wish::RemoteStatus | Wish::ChangeRemote(_)) =>
            {
                return Err(Complaint::NoDesktop);
            }
            Called::Nobody | Called::Other(_) => reach(mia, &build)?,
        };
        if mia.is_debugged && !Debugging::is_open(&mia.run) {
            return Err(Complaint::NotDebugged);
        }
        let reaction = caller.ask(serde_json::to_value(&call)?);
        // One that is about to end says nothing. The next round starts another.
        let Ok(reaction) = reaction else { continue };
        return match serde_json::from_value(reaction)? {
            Reaction::Done => Ok(()),
            Reaction::Remote(Ok(_)) => Ok(()),
            Reaction::Remote(Err(reason)) => Err(Complaint::Other(reason)),
            #[cfg(unix)]
            Reaction::OpenWindow(wish) => {
                let call = Call { wish, ..call };
                let mut window = mia.command();
                // They are in the call, and nothing that the window starts is to have them.
                mia_service::forget_tokens(&mut window);
                let call = serde_json::to_string(&call)?;
                Err(window.arg("window").arg(call).exec().into())
            }
            #[cfg(windows)]
            Reaction::OpenWindow(wish) => {
                let call = Call { wish, ..call };
                window::open(mia.clone(), call)
            }
        };
    }
}

/// The service for this data. It is started if there is none. One of another mia, from before an
/// update, is asked to make room and waited for.
fn reach(mia: &Mia, build: &Build) -> Result<Caller, Complaint> {
    /// How many times to look before the user is told what they wait for.
    const A_MOMENT: u32 = 10;
    let mut looks = 0;
    loop {
        match mia_link::call(&mia.run, build)? {
            Called::Service(caller) => return Ok(caller),
            Called::Nobody => start_service(mia)?,
            Called::Other(_) => {
                match looks {
                    0 => mia_link::end(&mia.run, End::WhenIdle)?,
                    A_MOMENT => complaint::tell_of_older_mia(),
                    _ => {}
                }
                looks += 1;
                thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

fn start_service(mia: &Mia) -> io::Result<()> {
    disinherit_std_handles();
    mia_service::start(mia)
}

fn launch(mia: &Mia) -> Result<(), Complaint> {
    disinherit_std_handles();
    Ok(mia_service::launch(mia, &Build::of_this_program()?)?)
}

/// For what mia itself has started, which passes on what is said here.
fn explained(outcome: Result<(), Complaint>) -> ExitCode {
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(complaint) => {
            eprintln!("{complaint}");
            ExitCode::FAILURE
        }
    }
}

fn told(outcome: Result<(), Complaint>) -> ExitCode {
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(complaint) => {
            complaint.tell();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_data_paths_hash_deterministically() {
        let a = hash_path(Path::new(r"C:\Users\Alice\mia-a"));
        let b = hash_path(Path::new(r"C:\Users\Alice\mia-b"));
        assert_eq!(a.len(), 16);
        assert_eq!(a, hash_path(Path::new(r"C:\Users\Alice\mia-a")));
        assert_ne!(a, b);
    }

    #[cfg(unix)]
    #[test]
    fn unix_default_uses_dot_mia_under_home() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let runtime = temp.path().join("run");

        let (data, run) = resolve_unix(None, Some(home.clone()), Some(runtime.clone())).unwrap();
        assert_eq!(data, home.join(".mia"));
        assert_eq!(run, runtime.join("mia"));

        let (data, fallback_run) = resolve_unix(None, Some(home.clone()), None).unwrap();
        assert_eq!(data, home.join(".mia"));
        assert_eq!(fallback_run, home.join(".mia").join("run"));
    }

    #[cfg(unix)]
    #[test]
    fn unix_custom_data_overrides_default_and_isolates_runtime_folder() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let runtime = temp.path().join("run");
        let custom = temp.path().join("custom");

        let (data, run) = resolve_unix(Some(&custom), Some(home), Some(runtime.clone())).unwrap();
        let canonical = fs::canonicalize(&custom).unwrap();
        let meta = fs::metadata(&canonical).unwrap();
        assert_eq!(data, canonical);
        assert_eq!(
            run,
            runtime
                .join("mia")
                .join(format!("{:x}-{:x}", meta.dev(), meta.ino()))
        );

        let (data, fallback_run) = resolve_unix(Some(&custom), None, None).unwrap();
        assert_eq!(data, canonical);
        assert_eq!(fallback_run, canonical.join("run"));
    }

    #[test]
    fn windows_default_uses_dot_mia_under_home_and_custom_overrides() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let custom = temp.path().join("custom");

        let (data, run) = resolve_windows(None, Some(home.clone())).unwrap();
        assert_eq!(data, home.join(".mia"));
        assert_eq!(run, home.join(".mia").join("run"));

        let (data, run) = resolve_windows(Some(&custom), Some(home.clone())).unwrap();
        let canonical = fs::canonicalize(&custom).unwrap();
        assert_eq!(data, canonical);
        assert_eq!(
            run,
            home.join(".mia").join("run").join(hash_path(&canonical))
        );

        let (data, fallback_run) = resolve_windows(Some(&custom), None).unwrap();
        assert_eq!(data, canonical);
        assert_eq!(fallback_run, canonical.join("run"));
    }

    #[test]
    fn missing_home_fails_when_no_custom_data_is_given() {
        #[cfg(unix)]
        assert!(resolve_unix(None, None, None).is_err());
        assert!(resolve_windows(None, None).is_err());
    }
}
