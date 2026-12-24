//! The service breaks, or is another one than before.

use std::{fs, path::PathBuf, process::Command};

use mia_domain::SessionState;

use crate::{desktop::*, notices::Notices, work::Work};

#[test]
fn a_window_starts_a_broken_service_again_and_shows_what_that_knows() {
    let desktop = Desktop::new();
    let work = Work::on(&desktop);
    let (mut mia, window) = desktop.open();
    let broken = desktop.sees_service();
    work.begins();
    broken.signal("KILL");
    broken.ends();
    let service = desktop.sees_service();
    desktop.wait_until("the old agent to end", |_| work.programs() == 0);
    mia.goes_on();
    assert_eq!(desktop.windows(), [window.as_str()]);

    // The window has heard that nothing is at work any more, and the new service that it is there.
    desktop.close(&window);
    service.ends();
    let state = work.state(&desktop);
    assert_eq!(state, SessionState::Stopped { interrupted: true });
}

#[test]
fn two_windows_have_the_same_service() {
    let desktop = Desktop::new();
    let (mut one, first) = desktop.open();
    let broken = desktop.sees_service();
    let call = serde_json::json!({
        "wish": { "Show": { "folder": null } },
        "desktop": { "DISPLAY": desktop.display() },
    });
    let mut two = desktop.start(&["window", &call.to_string()]);
    desktop.wait_until("two windows", |desktop| desktop.windows().len() == 2);
    assert_eq!(desktop.sees_service(), broken);

    // Both want a new one, and there is one of that, too.
    broken.signal("KILL");
    broken.ends();
    let service = desktop.sees_service();
    one.goes_on();
    two.goes_on();
    assert_eq!(desktop.sees_service(), service);

    desktop.close(&first);
    one.ends();
    service.goes_on();
    assert!(two.is_running());
    assert!(desktop.start(&["quit"]).ends().success());
    service.ends();
    assert!(two.ends().success());
}

/// Puts mia into the user's home, in place of the one that is there.
fn install(desktop: &Desktop) -> PathBuf {
    let mia = desktop.folder("bin").join("mia");
    let new = mia.with_extension("new");
    // Nobody can start a file that is open for writing. If this program had it open, every other
    // program that a test starts at that moment would have it too for a while.
    let copy = Command::new("cp").arg(MIA).arg(&new).status();
    assert!(copy.unwrap().success());
    fs::rename(new, &mia).unwrap();
    mia
}

#[test]
fn after_an_update_the_older_mia_makes_room_once_nobody_is_at_work() {
    let desktop = Desktop::new();
    let notices = Notices::on(&desktop);
    let work = Work::on(&desktop);
    let mia = install(&desktop);
    let mut before = desktop.start_this(&mia, &[]);
    desktop.sees_window();
    let older = desktop.sees_service();
    work.begins();

    install(&desktop);
    let mut after = desktop.start_this(&mia, &[]);
    assert_eq!(notices.sees_one().0, "mia opens in a while");
    assert!(older.is_running());
    assert!(work.programs() > 0);

    work.finish();
    older.ends();
    // The window that is open goes on as one of the new mia, or makes room as well.
    desktop.wait_until("one mia to leave", |_| {
        before.is_running() != after.is_running()
    });
    desktop.sees_window();
    let service = desktop.sees_service();
    assert_ne!(service, older);
    assert!(desktop.start_this(&mia, &["quit"]).ends().success());
    service.ends();
    let state = work.state(&desktop);
    assert_eq!(state, SessionState::Stopped { interrupted: false });
}

#[test]
fn a_service_that_breaks_again_and_again_waits_for_the_user() {
    let desktop = Desktop::new();
    let (mut mia, window) = desktop.open();
    for _ in 0..2 {
        let service = desktop.sees_service();
        service.signal("KILL");
        service.ends();
    }
    mia.goes_on();
    assert!(desktop.service().is_none());
    desktop.close(&window);
    assert!(mia.ends().success());
}
