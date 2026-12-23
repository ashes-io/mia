#![allow(dead_code)] // Each test file uses its own part of these helpers.

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use mia_terminal::{Command, Palette, Screen, Size, Terminal};

/// Runs a bash script in a terminal of 40 by 10 cells.
pub fn run(script: &str) -> Terminal {
    run_in(40, 10, script)
}

pub fn run_in(columns: u16, lines: u16, script: &str) -> Terminal {
    let size = Size {
        columns,
        lines,
        ..Size::default()
    };
    let command = Command::new("bash").args(["-c", script]);
    Terminal::spawn(&command, size, Palette::dark()).expect("bash starts")
}

/// Waits until `ready` holds, and fails with the screen as it is after ten seconds.
#[track_caller]
pub fn wait(terminal: &Terminal, ready: impl Fn(&Terminal) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(terminal) {
        if Instant::now() > deadline {
            panic!("gave up waiting; the screen shows {:#?}", lines(terminal));
        }
        sleep(Duration::from_millis(5));
    }
}

/// Waits until some line of the screen equals `line`.
#[track_caller]
pub fn wait_for_line(terminal: &Terminal, line: &str) {
    wait(terminal, |terminal| {
        lines(terminal).iter().any(|shown| shown == line)
    });
}

/// What a person reads on the screen, without spaces and empty lines at the end.
pub fn lines(terminal: &Terminal) -> Vec<String> {
    lines_of(&terminal.screen())
}

pub fn lines_of(screen: &Screen) -> Vec<String> {
    let mut lines = vec![String::new(); screen.lines];
    let mut filled = vec![0; screen.lines];
    for cell in &screen.cells {
        let line = &mut lines[cell.line];
        line.extend(std::iter::repeat_n(' ', cell.column - filled[cell.line]));
        line.push(cell.character);
        line.extend(&cell.combining);
        filled[cell.line] = cell.column + cell.width;
    }
    for line in &mut lines {
        line.truncate(line.trim_end().len());
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}
