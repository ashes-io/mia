//! The end of mia, which is also the end of everything it has started.

use std::time::Duration;

use mia_domain::*;

use crate::{agent::*, bench::*};

#[test]
fn nothing_starts_once_mia_is_quitting_and_every_agent_is_waited_for() {
    let bench = Bench::new();
    let (session, agent) = bench.session();
    // The agent does not leave, so quitting takes longer than this.
    assert!(!bench.engine.quit(Duration::from_millis(200)));
    let late = bench.tries(SessionCommand::Resume(session));
    assert_eq!(late, Err(Refused::Quitting));
    agent.leaves();
    assert!(bench.engine.quit(PATIENCE));
    assert!(bench.stage.is_empty());
}

#[test]
fn a_terminal_does_not_outlive_mia() {
    let bench = Bench::new();
    let mut new = bench.new_session(bench.project("work", true));
    new.mode = Some(Mode::Terminal);
    let session = new.id;
    bench.does(SessionCommand::Start(new));
    drop(bench.stage.enter());
    let shown = follow(bench.engine.session(session));
    let terminal = loop {
        if let Some(terminal) = shown.recv_timeout(PATIENCE).unwrap().terminal {
            break terminal;
        }
    };
    assert_eq!(terminal.exit(), None);
    assert!(bench.engine.quit(PATIENCE));
    assert!(terminal.exit().is_some());
}
