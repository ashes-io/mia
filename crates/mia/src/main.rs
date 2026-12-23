mod window;

use std::process::ExitCode;

const USAGE: &str = "\
usage: mia                       open the window
       mia mcp                   serve mia's tools to the agent that started this
       mia hook [--wait] EVENT   pass an agent's hook on to mia, or wait for mail";

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        [] => window(),
        ["mcp"] => mia_bridge::mcp(),
        ["hook", event] if !event.starts_with('-') => mia_bridge::hook(event, false),
        ["hook", "--wait", event] => mia_bridge::hook(event, true),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn window() -> ExitCode {
    let Some(folder) = dirs::data_dir() else {
        eprintln!("mia needs a home folder to keep its data in, and there is none");
        return ExitCode::FAILURE;
    };
    window::run(folder.join("mia"));
    ExitCode::SUCCESS
}
