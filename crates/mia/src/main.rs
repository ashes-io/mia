//! mia: the commands by which people, desktops, agents and mia itself start it.

mod complaint;
mod debug;
mod startup;
mod window;

use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io, iter, mem,
    os::unix::{fs::MetadataExt as _, process::CommandExt as _},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    thread,
    time::Duration,
};

use complaint::Complaint;
use mia_bridge::Debugging;
use mia_link::{Build, Called, Caller, End};
use mia_service::{Call, Desktop, Mia, Reaction, Wish};
use rustix::process::{Signal, getuid, set_parent_process_death_signal};

const USAGE: &str = "\
usage: mia [OPTIONS] [FOLDER]    open the window, with this folder as a project
       mia [OPTIONS] quit        end mia, and ask first if something is at work
       mia [OPTIONS] quit --now  end mia, and cut off what is at work
       mia [OPTIONS] service     work without a window, as long as there is something to do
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
       mia workflow              run the script of a workflow until it needs an agent
       mia start                 start the service, and return when it can be reached
       mia serve [SHELL]         be the service in the environment that is there
       mia window CALL           open a window for this call";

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
    fn mia(&self) -> Result<Mia, Complaint> {
        // Not every client passes the variable on to its MCP servers.
        let usual = || Some(PathBuf::from(format!("/run/user/{}", getuid().as_raw())));
        let run = dirs::runtime_dir().or_else(|| usual().filter(|it| it.is_dir()));
        let run = run.map(|run| run.join("mia"));
        let (data, run) = match &self.data {
            None => {
                let home = dirs::data_dir().ok_or("there is no home folder to keep anything in");
                let data = home.map_err(Complaint::other)?.join("mia");
                let run = run.unwrap_or_else(|| data.join("run"));
                (data, run)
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
                (data, run)
            }
        };
        Ok(Mia {
            program: env::current_exe()?,
            data,
            run,
            is_apart: self.data.is_some(),
            is_debugged: self.debug,
        })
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
    let mia = || options.mia();
    match words[..] {
        [] => told(mia().and_then(|mia| call(&mia, Wish::Show { folder: None }))),
        ["quit"] => told(mia().and_then(|mia| call(&mia, Wish::Quit))),
        // Whatever is at work is cut off.
        ["quit", "--now"] => told(mia().and_then(|mia| Ok(mia_link::end(&mia.run, End::Now)?))),
        ["service"] => told(mia().and_then(|mia| Err(mia_service::become_service(&mia).into()))),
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
            println!("mia {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["--help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        [word] if !word.starts_with('-') => {
            let folder = folder(Path::new(&arguments[0])).map(Some);
            told(folder.and_then(|folder| call(&mia()?, Wish::Show { folder })))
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
            Called::Nobody | Called::Other(_) if !call.desktop.has_display() => {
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
            Reaction::OpenWindow(wish) => {
                let call = Call { wish, ..call };
                let mut window = mia.command();
                // They are in the call, and nothing that the window starts is to have them.
                mia_service::forget_tokens(&mut window);
                let call = serde_json::to_string(&call)?;
                Err(window.arg("window").arg(call).exec().into())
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
            Called::Nobody => mia_service::start(mia)?,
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

fn launch(mia: &Mia) -> Result<(), Complaint> {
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
