//! How programs end, and that nothing they started stays behind.

mod common;

use std::{
    fs,
    thread::sleep,
    time::{Duration, Instant},
};

use common::{lines, run, wait, wait_for_line};
use mia_terminal::Exit;

const PLENTY: Duration = Duration::from_secs(30);

/// Whether a process with this argument is running.
fn is_running(argument: &str) -> bool {
    fs::read_dir("/proc")
        .expect("Linux")
        .flatten()
        .any(|entry| {
            let command = fs::read(entry.path().join("cmdline")).unwrap_or_default();
            command
                .split(|byte| *byte == 0)
                .any(|part| part == argument.as_bytes())
        })
}

#[test]
fn a_program_that_is_asked_to_stop_can_say_goodbye() {
    let terminal = run("trap 'echo bye; exit 4' TERM; echo up; while :; do read -t 0.02; done");
    wait_for_line(&terminal, "up");
    let started = Instant::now();
    terminal.stop(PLENTY);
    assert_eq!(terminal.wait(), Exit::Code(4));
    assert!(started.elapsed() < PLENTY / 2);
    assert_eq!(lines(&terminal), ["up", "bye"]);
}

#[test]
fn a_program_that_refuses_to_stop_is_killed_when_its_time_is_up() {
    let terminal = run("trap '' TERM HUP; echo up; while :; do sleep 0.02; done");
    wait_for_line(&terminal, "up");
    let started = Instant::now();
    terminal.stop(Duration::from_millis(400));
    assert_eq!(terminal.wait(), Exit::Signal(9));
    assert!(started.elapsed() >= Duration::from_millis(400));
}

#[test]
fn asking_again_can_only_shorten_the_time() {
    let terminal =
        run("trap 'echo asked' TERM; trap '' HUP; echo up; while :; do read -t 0.02; done");
    wait_for_line(&terminal, "up");
    let started = Instant::now();
    terminal.stop(PLENTY);
    terminal.stop(Duration::from_millis(300));
    terminal.stop(PLENTY);
    assert_eq!(terminal.wait(), Exit::Signal(9));
    assert!(started.elapsed() < PLENTY / 2);
    assert_eq!(lines(&terminal), ["up", "asked"], "it is asked once");
}

#[test]
fn a_shell_and_a_suspended_program_stop_without_being_killed() {
    let shell = run("exec bash --norc -i");
    wait(&shell, |shell| !lines(shell).is_empty());
    shell.stop(PLENTY);
    assert_ne!(shell.wait(), Exit::Signal(9));

    let suspended = run("echo up; kill -STOP $$; exit 1");
    wait_for_line(&suspended, "up");
    suspended.stop(PLENTY);
    assert_eq!(suspended.wait(), Exit::Signal(15));
}

#[test]
fn stopping_a_program_stops_everything_it_started() {
    // In its own process group, deaf to requests, and in a session of its own.
    let terminal = run(concat!(
        "set -m; sleep 70001 & set +m; ",
        "(trap '' TERM HUP; exec sleep 70002) & ",
        "setsid sleep 70003 & ",
        "sleep 0.1; echo up; read",
    ));
    let started = ["70001", "70002", "70003"];
    wait_for_line(&terminal, "up");
    assert!(started.into_iter().all(is_running));
    terminal.stop(Duration::from_millis(300));
    terminal.wait();
    assert_eq!(started.map(is_running), [false; 3]);
}

#[test]
fn a_program_that_ends_by_itself_leaves_nothing_on_its_terminal() {
    let terminal = run("nohup sleep 70004 > /dev/null 2>&1 & sleep 0.1; exit 7");
    wait(&terminal, |terminal| terminal.exit().is_some());
    assert_eq!(terminal.exit(), Some(Exit::Code(7)));
    assert_eq!(terminal.wait(), Exit::Code(7));
    assert!(!is_running("70004"));
}

#[test]
fn a_dropped_terminal_ends_its_program() {
    let terminal = run("sleep 70005 & echo up; wait");
    wait_for_line(&terminal, "up");
    drop(terminal);
    let deadline = Instant::now() + Duration::from_secs(10);
    while is_running("70005") {
        assert!(Instant::now() < deadline, "still running");
        sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_program_killed_from_outside_reports_the_signal() {
    assert_eq!(run("kill -SEGV $$").wait(), Exit::Signal(11));
}

#[test]
fn a_program_that_closed_its_terminal_is_followed_to_its_end() {
    let terminal =
        run("exec < /dev/null > /dev/null 2>&1; sleep 0.3; echo again > /dev/tty; exit 6");
    assert_eq!(terminal.wait(), Exit::Code(6));
    assert_eq!(lines(&terminal), ["again"]);
}

#[test]
fn stopping_a_program_that_has_ended_does_nothing() {
    let terminal = run("exit 2");
    terminal.wait();
    terminal.stop(PLENTY);
    assert_eq!(terminal.wait(), Exit::Code(2));
}
