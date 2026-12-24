mod complaint;
mod crash;
mod instance;
mod life;
mod shell;
mod startup;
mod tray;
mod window;

use std::{
    env,
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use complaint::Complaint;
use instance::{Call, Desktop, TOKENS, Wish};
use rustix::process::{Signal, set_parent_process_death_signal};

const USAGE: &str = "\
usage: mia [FOLDER]              open the window, with this folder as a project
       mia quit                  end the mia that runs
       mia --version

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

fn main() -> ExitCode {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    // No command holds anything that is not text, so what is not can only be a folder.
    let words: Vec<_> = arguments
        .iter()
        .map(|it| it.to_str().unwrap_or(""))
        .collect();
    match words[..] {
        [] => told(call(Wish::Show { folder: None })),
        ["quit"] => told(call(Wish::Quit)),
        ["mcp"] => mia_bridge::mcp(),
        ["hook", event] if !event.starts_with('-') => mia_bridge::hook(event, false),
        ["hook", "--wait", event] => mia_bridge::hook(event, true),
        ["keep", _, ..] => keep(&arguments[1], &arguments[2..]),
        ["ask", shell] => shell::become_shell(shell),
        ["tell"] => shell::tell(),
        ["window", call] => told(window(call, None)),
        ["window", call, silent] => told(window(call, Some(silent))),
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
                call(Wish::Show {
                    folder: Some(folder),
                })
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

/// Has the mia that runs do what the user wants, or starts one.
fn call(wish: Wish) -> Result<(), Complaint> {
    let desktop = Desktop::here();
    let call = Call { wish, desktop };
    match instance::pass_on(&places()?.run, &call) {
        Some(answer) => return answer.map_err(Complaint::Other),
        // There is nothing to end.
        None if call.wish == Wish::Quit => return Ok(()),
        None => call.desktop.check()?,
    }
    let mut mia = Command::new(env::current_exe()?);
    mia.arg("window").arg(serde_json::to_string(&call)?);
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
fn window(call: &str, silent: Option<&str>) -> Result<(), Complaint> {
    let (places, call) = (places()?, serde_json::from_str(call)?);
    mia_store::create_folder(&places.run)
        .map_err(|error| Complaint::Other(format!("{}: {error}", places.run.display())))?;
    life::run(places, call, silent.map(str::to_owned))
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

fn places() -> Result<Places, Complaint> {
    let data = dirs::data_dir().ok_or("there is no home folder to keep anything in");
    let data = data.map_err(Complaint::other)?.join("mia");
    let run = dirs::runtime_dir().map_or_else(|| data.join("run"), |run| run.join("mia"));
    Ok(Places { data, run })
}
