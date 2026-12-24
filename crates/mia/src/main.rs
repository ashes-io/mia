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
       mia window CALL           open the window in the environment that is there";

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
        [] => call(Wish::Show { folder: None }),
        ["quit"] => call(Wish::Quit),
        ["mcp"] => mia_bridge::mcp(),
        ["hook", event] if !event.starts_with('-') => mia_bridge::hook(event, false),
        ["hook", "--wait", event] => mia_bridge::hook(event, true),
        ["keep", _, ..] => keep(&arguments[1], &arguments[2..]),
        ["ask", shell] => shell::become_shell(shell),
        ["tell"] => shell::tell(),
        ["window", call] => window(call),
        ["--version"] => {
            println!("mia {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["--help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        [word] if !word.starts_with('-') => match folder(Path::new(&arguments[0])) {
            Ok(folder) => call(Wish::Show {
                folder: Some(folder),
            }),
            Err(error) => {
                eprintln!("mia: {}: {error}", arguments[0].display());
                ExitCode::FAILURE
            }
        },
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

fn folder(path: &Path) -> io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    match path.is_dir() {
        true => Ok(path),
        false => Err(io::ErrorKind::NotADirectory.into()),
    }
}

/// Has the mia that runs do what the user wants, or starts one.
fn call(wish: Wish) -> ExitCode {
    let fail = |words: &str| {
        eprintln!("mia: {words}");
        ExitCode::FAILURE
    };
    let Some(Places { run, .. }) = places() else {
        return fail("there is no home folder to keep anything in");
    };
    let call = Call {
        wish,
        desktop: Desktop::here(),
    };
    match instance::pass_on(&run, &call) {
        Some(Ok(())) => return ExitCode::SUCCESS,
        Some(Err(reason)) => return fail(&reason),
        // There is nothing to end.
        None if call.wish == Wish::Quit => return ExitCode::SUCCESS,
        None => {}
    }
    let environment = shell::environment();
    // From here on the program has the user's own environment, and so has all that it starts.
    let mut mia = Command::new(env::current_exe().unwrap_or_else(|_| "mia".into()));
    mia.arg("window")
        .arg(serde_json::to_string(&call).expect("a call is plain data"))
        .env_clear()
        .envs(environment);
    TOKENS.iter().for_each(|token| {
        mia.env_remove(token);
    });
    fail(&mia.exec().to_string())
}

fn window(call: &str) -> ExitCode {
    let (Some(places), Ok(call)) = (places(), serde_json::from_str(call)) else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    if let Err(error) = mia_store::create_folder(&places.run) {
        eprintln!("mia: {}: {error}", places.run.display());
        return ExitCode::FAILURE;
    }
    life::run(places, call)
}

/// `None` if the user has no home.
fn places() -> Option<Places> {
    let data = dirs::data_dir()?.join("mia");
    let run = dirs::runtime_dir().map_or_else(|| data.join("run"), |run| run.join("mia"));
    Some(Places { data, run })
}
