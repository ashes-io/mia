//! mia goes on without its window while there is something to do, and ends cleanly however it is
//! told to.

use std::{
    process::Stdio,
    time::{Duration, Instant},
};

use mia_domain::SessionState;
use mia_store::Store;

use crate::{desktop::*, login::Login, work::Work};

const INTERRUPTED: SessionState = SessionState::Stopped { interrupted: true };
const DONE: SessionState = SessionState::Stopped { interrupted: false };

#[test]
fn closing_the_window_ends_a_mia_with_nothing_to_do() {
    let desktop = Desktop::new();
    let (mut mia, window) = desktop.open();
    let service = desktop.sees_service();
    desktop.close(&window);
    let closed = Instant::now();
    assert!(mia.ends().success());
    service.ends();
    assert!(closed.elapsed() < Duration::from_secs(10));
    let (_, workbench) = Store::open(&desktop.data()).unwrap();
    assert!(
        workbench.settings.contains_key("window"),
        "how the window was left is lost"
    );
}

#[test]
fn an_agent_works_on_however_the_window_ends() {
    for end in ["closed", "killed", "without a display"] {
        let mut desktop = Desktop::new();
        let work = Work::on(&desktop);
        let (mut mia, window) = desktop.open();
        let service = desktop.sees_service();
        work.begins();
        match end {
            "closed" => desktop.close(&window),
            "killed" => mia.signal("KILL"),
            _ => desktop.end_display(),
        }
        mia.ends();
        service.goes_on();
        assert!(work.programs() > 0, "{end}");

        if end == "without a display" {
            desktop.begin_display();
        }
        let (_mia, window) = desktop.open();
        assert_eq!(desktop.sees_service(), service, "{end}");
        desktop.close(&window);
        work.finish();
        // Now there is nothing left to do.
        service.ends();
        assert_eq!(work.state(&desktop), DONE, "{end}");
    }
}

#[test]
fn mia_ends_in_the_middle_of_work_when_the_system_says_so() {
    for signal in ["TERM", "INT", "HUP"] {
        let desktop = Desktop::new();
        let work = Work::on(&desktop);
        let (mut mia, _) = desktop.open();
        let service = desktop.sees_service();
        work.begins();
        service.signal(signal);
        service.ends();
        assert!(mia.ends().success(), "{signal}");
        assert_eq!(work.programs(), 0, "{signal}");
        assert_eq!(work.state(&desktop), INTERRUPTED, "{signal}");
    }
}

#[test]
fn mia_ends_with_the_session_of_the_desktop() {
    for closed in [false, true] {
        let mut desktop = Desktop::new();
        let work = Work::on(&desktop);
        let (mut mia, window) = desktop.open();
        let service = desktop.sees_service();
        work.begins();
        if closed {
            desktop.close(&window);
        }
        desktop.end_session();
        service.ends();
        mia.ends();
        assert_eq!(work.programs(), 0);
        assert_eq!(work.state(&desktop), INTERRUPTED);
    }
}

#[test]
fn mia_ends_with_the_login_where_programs_and_their_bus_outlive_that() {
    let mut desktop = Desktop::new();
    let login = Login::on(&mut desktop);
    let work = Work::on(&desktop);
    let (_mia, window) = desktop.open();
    let service = desktop.sees_service();
    work.begins();
    desktop.close(&window);
    service.goes_on();
    login.ends();
    service.ends();
    assert_eq!(work.programs(), 0);
    assert_eq!(work.state(&desktop), INTERRUPTED);
}

#[test]
fn quitting_from_outside_asks_first_if_something_is_at_work() {
    let desktop = Desktop::new();
    let (mut mia, _) = desktop.open();
    let service = desktop.sees_service();
    assert!(desktop.start(&["quit"]).ends().success());
    service.ends();
    assert!(mia.ends().success());
    // There is nothing left to end.
    assert!(desktop.start(&["quit"]).ends().success());

    let work = Work::on(&desktop);
    let (mut mia, window) = desktop.open();
    let service = desktop.sees_service();
    work.begins();
    desktop.close(&window);
    mia.ends();
    let mut asking = desktop.start(&["quit"]);
    // The question needs a window.
    desktop.sees_window();
    service.goes_on();
    desktop.quit();
    assert!(asking.ends().success());
    assert_eq!(work.state(&desktop), INTERRUPTED);
}

#[test]
fn mia_works_without_any_display() {
    let mut desktop = Desktop::new();
    let work = Work::on(&desktop);
    desktop.end_display();
    let run = |arguments: &[&str]| {
        let mut mia = desktop.command(program());
        mia.env_remove("DISPLAY").args(arguments);
        mia.stderr(Stdio::piped()).spawn().unwrap()
    };
    let mut mia = run(&["service"]);
    work.begins();
    let service = desktop.sees_service();

    for (arguments, words) in [
        (&[][..], "There is no desktop here."),
        (&["quit"], "The command `mia quit --now` cuts it off"),
    ] {
        let told = run(arguments).wait_with_output().unwrap();
        assert!(!told.status.success());
        let told = String::from_utf8(told.stderr).unwrap();
        assert!(told.contains(words), "{told}");
        assert!(service.is_running());
    }
    assert!(run(&["quit", "--now"]).wait().unwrap().success());
    assert!(mia.wait().unwrap().success());
    assert_eq!(work.programs(), 0);
    assert_eq!(work.state(&desktop), INTERRUPTED);
}
