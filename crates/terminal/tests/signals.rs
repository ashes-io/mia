//! What programs report to their terminal besides text.

mod common;

use std::time::Duration;

use common::{lines, run, wait_for_line};
use mia_terminal::{Event, Events, Exit, Need, State, Status, Terminal};

/// Runs `script` after a key press, so that nothing it reports is missed.
fn follow(script: &str) -> (Terminal, Events) {
    let terminal = run(&format!("read -s; {script}"));
    let events = terminal.subscribe();
    terminal.type_text("\n");
    (terminal, events)
}

/// Everything but redraws that is reported until the program has ended.
fn reported(script: &str) -> Vec<Event> {
    let (_terminal, events) = follow(script);
    let mut reported = Vec::new();
    while let Some(event) = events.next_blocking() {
        let ended = matches!(event, Event::Exited(_));
        if event != Event::Screen {
            reported.push(event);
        }
        if ended {
            break;
        }
    }
    reported
}

fn statuses(script: &str) -> Vec<Option<Status>> {
    let status = |event| match event {
        Event::Status(status) => Some(status),
        _ => None,
    };
    reported(script).into_iter().filter_map(status).collect()
}

fn states(script: &str) -> Vec<Option<State>> {
    statuses(script)
        .into_iter()
        .map(|status| status.map(|status| status.state))
        .collect()
}

/// A bash function that sends one status report.
const STATUS: &str = r#"status() { printf '\e]7501;%s\e\\' "$1"; };"#;

#[test]
fn every_state_is_published_in_order() {
    let script = format!(
        "{STATUS} for state in idle working blocked:kind=permission blocked:kind=question \
         blocked:kind=auth blocked done error clear; do status state=$state; done"
    );
    assert_eq!(
        states(&script),
        [
            Some(State::Idle),
            Some(State::Working),
            Some(State::Blocked(Some(Need::Permission))),
            Some(State::Blocked(Some(Need::Question))),
            Some(State::Blocked(Some(Need::SignIn))),
            Some(State::Blocked(None)),
            Some(State::Done),
            Some(State::Error),
            None,
        ]
    );
}

#[test]
fn a_report_carries_text_for_people() {
    let script = format!(
        "{STATUS} status \"state=blocked:kind=permission:app=antigravity:title=$(printf 你好 | base64):\
         msg=$(printf 'Approve Bash: rm -rf x' | base64 -w0)\"; \
         status state=working:progress=40:app=brew; status state=done:progress=40"
    );
    let statuses: Vec<_> = statuses(&script).into_iter().flatten().collect();
    let [blocked, working, done] = &statuses[..] else {
        panic!("{statuses:?}")
    };
    assert_eq!(blocked.app.as_deref(), Some("antigravity"));
    assert_eq!(blocked.title.as_deref(), Some("你好"));
    assert_eq!(blocked.message.as_deref(), Some("Approve Bash: rm -rf x"));
    assert_eq!(
        (working.app.as_deref(), working.progress),
        (Some("brew"), Some(40))
    );
    // Each report replaces the one before it, and progress only means something during work.
    assert_eq!((done.app.as_deref(), done.progress), (None, None));
}

#[test]
fn the_support_query_is_echoed_with_the_ending_it_was_asked_with() {
    let ask = |query, length: usize| {
        let script =
            format!("stty raw -echo; printf '{query}'; head -c {length} | cat -v; echo; read");
        let terminal = run(&script);
        common::wait(&terminal, |terminal| !lines(terminal).is_empty());
        lines(&terminal)[0].clone()
    };
    assert_eq!(ask(r"\e]7501;?\e\\", 10), r"^[]7501;?^[\");
    // Programs ask for the device attributes next, and take a reply to that first for a no.
    assert_eq!(ask(r"\e]7501;?\a\e[c", 12), "^[]7501;?^G^[[?");
}

#[test]
fn a_report_split_across_writes_arrives_whole() {
    let script = r"printf '\e]75'; sleep 0.1; printf '01;state=do'; sleep 0.1; printf 'ne\e'; sleep 0.1; printf '\\'";
    assert_eq!(states(script), [Some(State::Done)]);
}

#[test]
fn unknown_and_malformed_reports_change_nothing() {
    let ignored = [
        "state=sleeping",
        "kind=permission",
        "",
        "?;?",
        "state=done;x=1",
        // Not base64, and not text in UTF-8.
        "state=done:msg=A",
        "state=done:title=/w==",
        // A line break, encoded.
        "state=done:msg=YQpi",
        // About a part of the program, not all of it.
        "state=done:id=build/test",
        "state=clear:id=build",
    ];
    for report in ignored {
        assert_eq!(
            states(&format!("{STATUS} status '{report}'")),
            [],
            "{report}"
        );
    }
    let too_long = format!("{STATUS} status state=done:msg=$(head -c 3000 /dev/zero | base64 -w0)");
    assert_eq!(states(&too_long), []);
}

#[test]
fn unknown_fields_are_skipped_and_the_rest_counts() {
    let script = format!(
        "{STATUS} status 'state=idle: state = done :colour=red:=x:novalue:kind=nap:app=a b'"
    );
    let statuses = statuses(&script);
    let [Some(status)] = &statuses[..] else {
        panic!("{statuses:?}")
    };
    assert_eq!((status.state, &status.app), (State::Done, &None));
}

#[test]
fn the_current_status_ends_with_what_it_describes() {
    let after = |script: &str| {
        let terminal = run(&format!("{STATUS} {script}"));
        terminal.wait();
        terminal.status().map(|status| status.state)
    };
    assert_eq!(after("status state=working"), None);
    assert_eq!(after("status state=blocked:kind=question"), None);
    assert_eq!(after("status state=done"), Some(State::Done));
    assert_eq!(after("status state=error"), Some(State::Error));
    // A full reset, and the start of a shell prompt.
    assert_eq!(after(r"status state=done; printf '\ec'"), None);
    assert_eq!(
        states(&format!(
            r"{STATUS} status state=working; printf '\e]133;A\a'"
        )),
        [Some(State::Working), None]
    );
    assert_eq!(
        states(&format!(r"{STATUS} status state=done; printf '\e]133;A\a'")),
        [Some(State::Done)]
    );
}

#[test]
fn notifications_and_bells_are_published() {
    let notification = |title: Option<&str>, body: &str| Event::Notification {
        title: title.map(str::to_owned),
        body: body.to_owned(),
    };
    assert_eq!(
        reported(
            r"printf '\e]9;Build; done\a\e]777;notify;mia;完成\e\\\a'; printf '\e]9;4;1;50\a\e]9;4\a'"
        ),
        [
            notification(None, "Build; done"),
            notification(Some("mia"), "完成"),
            Event::Bell,
            Event::Exited(Exit::Code(0)),
        ]
    );
}

#[test]
fn the_title_follows_the_program() {
    let (terminal, events) =
        follow(r"printf '\e[22;0t\e]0;π - mia\a'; read -s; printf '\e[23;0t'; read");
    while events.next_blocking() != Some(Event::Title) {}
    assert_eq!(terminal.title().as_deref(), Some("π - mia"));
    terminal.type_text("\n");
    while events.next_blocking() != Some(Event::Title) {}
    assert_eq!(terminal.title(), None);
}

#[test]
fn a_program_can_fill_the_clipboard_but_not_read_it() {
    assert_eq!(
        reported(r"printf '\e]52;c;5L2g5aW9\a\e]52;c;?\a'"),
        [Event::Copy("你好".into()), Event::Exited(Exit::Code(0))]
    );
}

#[test]
fn a_flood_of_output_does_not_pile_up_events() {
    let (terminal, events) = follow(r"for i in {1..20000}; do printf 'x\a\e]0;%s\a' $i; done");
    terminal.wait();
    let mut waiting = Vec::new();
    while let Some(event) = events.next_blocking() {
        waiting.push(event);
        if matches!(waiting.last(), Some(Event::Exited(_))) {
            break;
        }
    }
    assert!(waiting.len() <= 4, "{} events were waiting", waiting.len());
    assert_eq!(terminal.title().as_deref(), Some("20000"));
}

#[test]
fn several_followers_hear_the_same_and_one_may_leave() {
    let terminal = run("read; echo one; read; echo two; exit 5");
    let (first, second) = (terminal.subscribe(), terminal.subscribe());
    terminal.type_text("\n");
    wait_for_line(&terminal, "one");
    drop(first);
    terminal.type_text("\n");
    while second.next_blocking() != Some(Event::Exited(Exit::Code(5))) {}
    assert_eq!(terminal.exit(), Some(Exit::Code(5)));
}

#[test]
fn followers_of_a_dropped_terminal_are_told_that_nothing_more_will_come() {
    let terminal = run("sleep 0.1");
    let events = terminal.subscribe();
    terminal.wait();
    drop(terminal);
    let started = std::time::Instant::now();
    while events.next_blocking().is_some() {}
    assert!(started.elapsed() < Duration::from_secs(5));
}
