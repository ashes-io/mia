mod data;

use std::{
    cell::{OnceCell, RefCell},
    process::ExitCode,
    rc::Rc,
};

use gpui_kit::{App, WeakEntity};
use mia_ui::{Assets, MainWindow};

use crate::data::Data;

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
    let data = RefCell::new(Data::open(folder.join("mia")));
    gpui_kit::application().with_assets(Assets).run(|cx| {
        mia_ui::init(cx);
        let state = data.borrow().state();
        let window = Rc::new(OnceCell::<WeakEntity<MainWindow>>::new());
        let opened = window.clone();
        let send = move |command, cx: &mut App| {
            data.borrow_mut().obey(command);
            let state = data.borrow().state();
            if let Some(window) = window.get() {
                // The last command arrives when the window is gone.
                window.update(cx, |window, cx| window.show(state, cx)).ok();
            }
        };
        let opening = MainWindow::open(state, send, cx);
        cx.spawn(async move |cx| match opening.await {
            Ok(window) => {
                opened.get_or_init(|| window.downgrade());
            }
            Err(error) => {
                eprintln!("mia cannot open its window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    ExitCode::SUCCESS
}
