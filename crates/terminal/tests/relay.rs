//! Terminals that are shown in another process than their own.

mod common;

use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use common::{lines, run, wait, wait_for_line};
use mia_terminal::{Exit, Key, Size, Terminal};

/// Shows a terminal as another process would.
fn shown(terminal: &Arc<Terminal>) -> Terminal {
    let program = terminal.clone();
    let (shown, mirror) = Terminal::mirror(move |act| program.act(act));
    let relay = terminal.relay();
    thread::spawn(move || {
        loop {
            mirror.show(&common::block_on(relay.next()));
        }
    });
    shown
}

#[test]
fn a_program_is_seen_and_used_from_elsewhere_from_its_beginning_to_its_end() {
    let script = "seq 30; printf '\\e]0;the title\\a? '; read word; echo got $word; exit 3";
    let terminal = Arc::new(run(script));
    wait_for_line(&terminal, "?");
    let shown = shown(&terminal);
    wait_for_line(&shown, "?");
    assert_eq!(lines(&shown), lines(&terminal));
    assert_eq!(shown.screen().history, terminal.screen().history);
    assert_eq!(shown.title().as_deref(), Some("the title"));

    shown.type_text("好 word");
    assert!(shown.press(&Key::Enter.into()));
    wait_for_line(&shown, "got 好 word");
    wait(&shown, |it| it.exit().is_some());
    assert_eq!(shown.exit(), Some(Exit::Code(3)));
    assert_eq!(shown.wait(), Exit::Code(3));

    // It can still be seen after that.
    let late = self::shown(&terminal);
    wait(&late, |it| it.exit() == Some(Exit::Code(3)));
    assert_eq!(lines(&late), lines(&terminal));
}

#[test]
fn a_program_learns_the_size_of_the_window_elsewhere() {
    let script = "trap 'stty size' WINCH; echo ready; while :; do sleep 0.05; done";
    let terminal = Arc::new(run(script));
    let shown = shown(&terminal);
    wait_for_line(&shown, "ready");
    shown.resize(Size {
        columns: 50,
        lines: 12,
        ..Size::default()
    });
    wait_for_line(&shown, "12 50");
    assert_eq!((shown.size().columns, terminal.size().columns), (50, 50));
}

#[test]
fn a_program_is_answered_once_however_many_look_on() {
    // It asks where the cursor is.
    let script = r#"stty -echo; echo ready; read; printf '\e[6n'; read -rsd R one;
        read -rsd R -t 0.5 two; echo "${#one} ${#two}""#;
    let terminal = Arc::new(run(script));
    let [first, second] = [shown(&terminal), shown(&terminal)];
    wait_for_line(&first, "ready");
    wait_for_line(&second, "ready");
    first.press(&Key::Enter.into());
    wait_for_line(&second, "5 0");
}

/// How long it takes from a key until its character is on the screen.
#[test]
fn a_key_is_echoed_from_elsewhere_about_as_fast_as_here() {
    let terminal = Arc::new(run("stty raw -echo; cat"));
    let shown = shown(&terminal);
    let echo = |it: &Terminal, letter: char| {
        let begun = Instant::now();
        let events = it.subscribe();
        it.type_text(&letter.to_string());
        while !it.screen().text().ends_with(letter) {
            events.next_blocking();
        }
        begun.elapsed()
    };
    echo(&shown, 'a');
    let median = |it: &Terminal| {
        let mut times: Vec<_> = "bcdefghijklmnopqrstu"
            .chars()
            .map(|c| echo(it, c))
            .collect();
        times.sort();
        times[times.len() / 2]
    };
    let (here, elsewhere) = (median(&terminal), median(&shown));
    println!("here {here:?}, elsewhere {elsewhere:?}");
    assert!(
        elsewhere < here + Duration::from_millis(5),
        "{here:?} {elsewhere:?}"
    );
}
