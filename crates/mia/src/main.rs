use std::process::ExitCode;

use gpui_kit::{
    AppContext as _, TaskExt as _, WindowBounds, WindowOptions, assets::Assets,
    component::TitleBar, px, size,
};
use mia_ui::Workbench;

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
    gpui_kit::application().with_assets(Assets).run(|cx| {
        gpui_kit::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1400.), px(860.)), cx)),
            app_id: Some("mia".into()),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("mia");
            cx.new(|_| Workbench)
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    ExitCode::SUCCESS
}
