mod complaint;
mod crash;
mod debug;
mod instance;
mod life;
mod shell;
mod startup;
mod tray;
mod window;

use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io, iter,
    os::unix::{fs::MetadataExt as _, process::CommandExt as _},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use complaint::Complaint;
use instance::{Call, Desktop, TOKENS, Wish};
use mia_bridge::Debugging;
use rustix::process::{Signal, getuid, set_parent_process_death_signal};

const USAGE: &str = "\
usage: mia [OPTIONS] [FOLDER]    open the window, with this folder as a project
       mia [OPTIONS] quit        end the mia that runs
       mia [OPTIONS] mcp         show and operate the mia that runs with --debug, for an MCP client
       mia --version

options:
       --data DATA               keep everything in this folder, apart from any other mia
       --debug                   let every program of yours see and use the window through
                                 `mia mcp`, as if it were you. mia does not tell its agents
                                 of it and refuses them, but they run as you do: with --debug,
                                 give them only work that you would trust them with yourself

for agents and for mia itself:
       mia mcp                   serve mia's tools to the agent that started this
       mia hook [--wait] EVENT   pass an agent's hook on to mia, or wait for mail
       mia keep PROGRAM ...      become this program, but end when mia does
       mia ask SHELL             become this shell and have it tell its environment
       mia tell                  tell it
       mia window CALL [SHELL]   open the window in the environment that is there";

/// Where mia keeps its things.
pub struct Places {
    /// What lasts.
    pub data: PathBuf,
    /// What is gone when the system has started again.
    pub run: PathBuf,
}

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
        let mut given = std::mem::take(arguments).into_iter();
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
}

fn main() -> ExitCode {
    let mut arguments: Vec<OsString> = env::args_os().skip(1).collect();
    let Some(options) = Options::take(&mut arguments) else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    // No command holds anything that is not text, so what is not can only be a folder.
    let words: Vec<_> = arguments
        .iter()
        .map(|it| it.to_str().unwrap_or(""))
        .collect();
    match words[..] {
        [] => told(call(&options, Wish::Show { folder: None })),
        ["quit"] => told(call(&options, Wish::Quit)),
        ["mcp"] => mcp(options.data),
        ["hook", event] if !event.starts_with('-') => mia_bridge::hook(event, false),
        ["hook", "--wait", event] => mia_bridge::hook(event, true),
        ["keep", _, ..] => keep(&arguments[1], &arguments[2..]),
        ["ask", shell] => shell::become_shell(shell),
        ["tell"] => shell::tell(),
        ["window", call] => told(window(&options, call, None)),
        ["window", call, silent] => told(window(&options, call, Some(silent))),
        ["--version"] => {
            println!("mia {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["--help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        [word] if !word.starts_with('-') => {
            let folder = folder(Path::new(&arguments[0]));
            told(folder.and_then(|folder| {
                let folder = Some(folder);
                call(&options, Wish::Show { folder })
            }))
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

/// The system asks it to end when mia has ended, even if mia was killed.
fn keep(program: &OsStr, arguments: &[OsString]) -> ExitCode {
    let error = match set_parent_process_death_signal(Some(Signal::TERM)) {
        Ok(()) => Command::new(program).args(arguments).exec(),
        Err(error) => error.into(),
    };
    eprintln!("{}: {error}", program.display());
    ExitCode::FAILURE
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
fn mcp(data: Option<PathBuf>) -> ExitCode {
    match data {
        Some(data) => {
            // The folder may be there only later, and be another one after that.
            let run = move || places(Some(&data)).into_iter().map(|it| it.run).collect();
            mia_bridge::debug(run)
        }
        None => mia_bridge::mcp(|| {
            let run = places(None).into_iter().map(|it| it.run);
            run.flat_map(|run| {
                let others = fs::read_dir(&run).into_iter().flatten().flatten();
                let others: Vec<_> = others.map(|it| it.path()).collect();
                iter::once(run).chain(others)
            })
            .collect()
        }),
    }
}

/// Has the mia that runs do what the user wants, or starts one.
fn call(options: &Options, wish: Wish) -> Result<(), Complaint> {
    let desktop = Desktop::here();
    let call = Call { wish, desktop };
    let Places { data, run } = places(options.data.as_deref())?;
    match instance::pass_on(&run, &call) {
        Some(Ok(())) if options.debug && !Debugging::is_open(&run) => {
            let words = "it runs already, but without --debug. End it first with `mia quit`";
            return Err(Complaint::other(words));
        }
        Some(answer) => return answer.map_err(Complaint::Other),
        // There is nothing to end.
        None if call.wish == Wish::Quit => return Ok(()),
        None => call.desktop.check()?,
    }
    let mut mia = Command::new(env::current_exe()?);
    mia.arg("window").arg(serde_json::to_string(&call)?);
    if options.debug {
        mia.arg("--debug");
    }
    if options.data.is_some() {
        mia.arg("--data").arg(data);
    }
    // From here on the program has the user's own environment, and so has all that it starts.
    match shell::environment() {
        Ok(environment) => mia.env_clear().envs(environment),
        Err(shell) => mia.arg(shell),
    };
    TOKENS.iter().for_each(|token| {
        mia.env_remove(token);
    });
    Err(mia.exec().into())
}

/// `silent` is the user's login shell, if that has not told its environment.
fn window(options: &Options, call: &str, silent: Option<&str>) -> Result<(), Complaint> {
    let (places, call) = (
        places(options.data.as_deref())?,
        serde_json::from_str(call)?,
    );
    mia_store::create_folder(&places.run)
        .map_err(|error| Complaint::Other(format!("{}: {error}", places.run.display())))?;
    life::run(places, options.debug, call, silent.map(str::to_owned))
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

/// Where the mia with this data keeps its things. Without any it is the user's usual one.
fn places(data: Option<&Path>) -> Result<Places, Complaint> {
    // Not every client passes the variable on to its MCP servers.
    let usual = || Some(PathBuf::from(format!("/run/user/{}", getuid().as_raw())));
    let run = dirs::runtime_dir().or_else(|| usual().filter(|it| it.is_dir()));
    let run = run.map(|run| run.join("mia"));
    let Some(data) = data else {
        let data = dirs::data_dir().ok_or("there is no home folder to keep anything in");
        let data = data.map_err(Complaint::other)?.join("mia");
        let run = run.unwrap_or_else(|| data.join("run"));
        return Ok(Places { data, run });
    };
    mia_store::create_folder(data)?;
    let data = fs::canonicalize(data)?;
    let folder = fs::metadata(&data)?;
    let run = match run {
        // The way to a socket has to be short, and that to the data may not be.
        Some(run) => run.join(format!("{:x}-{:x}", folder.dev(), folder.ino())),
        None => data.join("run"),
    };
    Ok(Places { data, run })
}
