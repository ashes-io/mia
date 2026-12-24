//! However often mia is started, there is one of it.

use mia_store::Store;

use crate::desktop::*;

#[test]
fn starting_mia_again_brings_its_window_to_the_front() {
    let mut desktop = Desktop::new();
    let (mut first, window) = desktop.open();
    desktop.open_another();
    assert!(!desktop.is_in_front(&window));

    let mut second = desktop.start(&[]);
    assert!(second.ends().success());
    desktop.wait_until("mia in front", |desktop| desktop.is_in_front(&window));
    assert_eq!(desktop.windows(), [window]);
    assert!(first.is_running());
}

#[test]
fn a_folder_becomes_a_project_whether_mia_runs_or_not() {
    let desktop = Desktop::new();
    let (one, two) = (desktop.folder("one"), desktop.folder("two"));
    let mut first = desktop.start(&[text(&one)]);
    let window = desktop.sees_window();
    let service = desktop.sees_service();
    assert!(desktop.start(&[text(&two)]).ends().success());
    // Once more changes nothing.
    assert!(desktop.start(&[text(&two)]).ends().success());
    desktop.close(&window);
    assert!(first.ends().success());
    service.ends();

    let (_, workbench) = Store::open(&desktop.data()).unwrap();
    let projects: Vec<_> = workbench
        .projects
        .iter()
        .map(|it| (&it.path, it.trusted))
        .collect();
    assert_eq!(projects, [(&one, false), (&two, false)]);
}

#[test]
fn of_two_mias_started_at_the_same_moment_one_stays() {
    let desktop = Desktop::new();
    let mut both = [desktop.start(&[]), desktop.start(&[])];
    desktop.sees_window();
    desktop.wait_until("one mia to leave", |_| {
        both.iter_mut()
            .map(Mia::is_running)
            .filter(|it| *it)
            .count()
            == 1
    });
    both.iter_mut().for_each(|mia| {
        if !mia.is_running() {
            assert!(mia.ends().success());
        } else {
            mia.goes_on();
        }
    });
    assert_eq!(desktop.windows().len(), 1);
}

#[test]
fn what_a_killed_mia_leaves_behind_is_no_obstacle() {
    let desktop = Desktop::new();
    let (mut first, _) = desktop.open();
    let service = desktop.sees_service();
    first.signal("KILL");
    service.signal("KILL");
    assert!(!first.ends().success());
    service.ends();
    desktop.sees_no_window();
    let (mut next, _) = desktop.open();
    next.goes_on();
}

#[test]
fn the_command_line_speaks_the_language_of_the_user() {
    for (locale, words) in [
        ("en_US.UTF-8", "end mia, and cut off what is at work"),
        ("zh_CN.UTF-8", "结束 mia，中断正在进行的工作"),
    ] {
        let mut mia = std::process::Command::new(env!("CARGO_BIN_EXE_mia"));
        let told = mia.arg("--help").env_clear().env("LANG", locale).output();
        let told = String::from_utf8(told.unwrap().stdout).unwrap();
        assert!(told.contains(words), "{locale}: {told}");
    }
}
