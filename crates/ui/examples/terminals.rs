//! Shows shell commands side by side, each in a terminal of its own.
//! Usage: terminals [--light] [--columns=N] <shell command>...

use std::{sync::Arc, time::Duration};

use gpui_kit::{component::ThemeMode, *};
use mia_terminal::{Command, Size as TerminalSize, Terminal};
use mia_ui::{
    ActivePalette as _, Assets, Language, TerminalPane, TerminalPaneEvent, TerminalTheme,
    choose_appearance,
};

struct Terminals {
    panes: Vec<Entity<TerminalPane>>,
    columns: usize,
}

impl Render for Terminals {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.panes.chunks(self.columns).map(|panes| {
            let panes = panes
                .iter()
                .map(|pane| div().flex_1().min_w_0().h_full().child(pane.clone()));
            div().flex().flex_1().min_h_0().gap(px(1.)).children(panes)
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(1.))
            .bg(cx.palette().line)
            .children(rows)
    }
}

fn main() {
    let (options, commands): (Vec<_>, Vec<_>) = std::env::args()
        .skip(1)
        .partition(|argument| argument.starts_with("--"));
    let light = options.iter().any(|option| option == "--light");
    let columns = options
        .iter()
        .find_map(|option| option.strip_prefix("--columns=")?.parse().ok());
    let mode = if light {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    let theme = TerminalTheme::of(mode, Language::EN);
    let terminals: Vec<_> = commands
        .iter()
        .map(|command| {
            let command = Command::new("bash").args(["-c", command]);
            Terminal::spawn(&command, TerminalSize::default(), theme.palette).map(Arc::new)
        })
        .collect::<Result<_, _>>()
        .expect("the programs start");

    let shown = terminals.clone();
    application().with_assets(Assets).run(move |cx| {
        mia_ui::init(cx);
        choose_appearance(Some(mode), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            app_id: Some("mia-terminals".into()),
            ..Default::default()
        };
        open_window(options, cx, move |window, cx| {
            window.set_window_title("Terminals");
            let panes: Vec<_> = shown
                .into_iter()
                .map(|terminal| cx.new(|cx| TerminalPane::new(terminal, theme.clone(), window, cx)))
                .collect();
            for pane in &panes {
                cx.subscribe(pane, |_, event, cx| {
                    let TerminalPaneEvent::OpenLink(link) = event else {
                        return;
                    };
                    cx.open_url(link)
                })
                .detach();
            }
            if let Some(first) = panes.first() {
                window.focus(&first.focus_handle(cx), cx);
            }
            cx.new(|_| Terminals {
                panes,
                columns: columns.unwrap_or(2),
            })
        })
        .detach_and_log_err(cx);
    });

    // Closing the window leaves no program behind.
    for terminal in &terminals {
        terminal.stop(Duration::from_secs(2));
    }
    for terminal in &terminals {
        terminal.wait();
    }
}
