//! mia goes on without its window while there is something to do, and ends cleanly however it is
//! told to.

use mia_domain::SessionState;

use crate::{desktop::*, work::Work};

const INTERRUPTED: SessionState = SessionState::Stopped { interrupted: true };

#[test]
fn closing_the_window_ends_a_mia_with_nothing_to_do() {
    let desktop = Desktop::new();
    let (mut mia, window) = desktop.open();
    desktop.close(&window);
    assert!(mia.ends().success());
}

#[test]
fn an_agent_works_on_while_the_window_is_closed() {
    let desktop = Desktop::new();
    let work = Work::on(&desktop);
    let (mut mia, window) = desktop.open();
    work.begins();
    desktop.close(&window);
    mia.goes_on();
    assert!(work.programs() > 0);

    assert!(desktop.start(&[]).ends().success());
    assert!(mia.is_running());
    work.finish();
    let mut visits = Vec::new();
    // Once nothing goes on any more, closing the window ends mia.
    desktop.wait_until("the end of the work", |desktop| {
        desktop.close(&desktop.sees_window());
        mia.has_ended_soon() || {
            visits.push(desktop.start(&[]));
            false
        }
    });
    drop(visits);
    assert!(mia.ends().success());
    assert_eq!(
        work.state(&desktop),
        SessionState::Stopped { interrupted: false }
    );
}

#[test]
fn mia_ends_in_the_middle_of_work_when_the_system_says_so() {
    for signal in ["TERM", "INT", "HUP"] {
        let desktop = Desktop::new();
        let work = Work::on(&desktop);
        let (mut mia, _) = desktop.open();
        work.begins();
        mia.signal(signal);
        assert!(mia.ends().success(), "{signal}");
        assert_eq!(work.programs(), 0, "{signal}");
        assert_eq!(work.state(&desktop), INTERRUPTED, "{signal}");
    }
}

#[test]
fn mia_ends_with_the_desktop_whether_it_has_a_window_or_not() {
    for closed in [false, true] {
        let mut desktop = Desktop::new();
        let work = Work::on(&desktop);
        let (mut mia, window) = desktop.open();
        work.begins();
        if closed {
            desktop.close(&window);
        }
        desktop.end_display();
        mia.ends();
        assert_eq!(work.programs(), 0);
        assert_eq!(work.state(&desktop), INTERRUPTED);
    }
}

#[test]
fn quitting_from_outside_asks_first_if_something_is_at_work() {
    let desktop = Desktop::new();
    let (mut mia, _) = desktop.open();
    assert!(desktop.start(&["quit"]).ends().success());
    assert!(mia.ends().success());
    // There is nothing left to end.
    assert!(desktop.start(&["quit"]).ends().success());

    let work = Work::on(&desktop);
    let (mut mia, window) = desktop.open();
    work.begins();
    desktop.close(&window);
    assert!(desktop.start(&["quit"]).ends().success());
    // The question needs the window.
    desktop.sees_window();
    mia.goes_on();
    desktop.quit(&mut mia);
    assert!(mia.ends().success());
    assert_eq!(work.state(&desktop), INTERRUPTED);
}

#[test]
fn after_a_crash_the_session_is_there_and_its_agent_is_gone() {
    let desktop = Desktop::new();
    let work = Work::on(&desktop);
    let (mut mia, _) = desktop.open();
    work.begins();
    mia.signal("KILL");
    mia.ends();
    let (mut next, _) = desktop.open();
    desktop.wait_until("the old agent to end", |_| work.programs() == 0);
    next.signal("TERM");
    next.ends();
    assert_eq!(work.state(&desktop), INTERRUPTED);
}
