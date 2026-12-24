//! A launcher starts mia without what the user's shell sets up.

use std::{fs, process::Command};

use crate::{desktop::*, work::Work};

/// Starts mia with an empty `PATH` and this profile for its login shell.
fn start(desktop: &mut Desktop, shell: &str, profile: &str) -> Mia {
    fs::write(desktop.home().join(".bash_profile"), profile).unwrap();
    desktop.set("SHELL", shell);
    desktop.set("PATH", "");
    desktop.start(&[])
}

/// A profile that sets up all that Claude Code needs.
fn profile(work: &Work) -> String {
    let variables = Work::environment(&work.mock);
    let exports = variables.map(|(name, value)| format!("export {name}='{value}'\n"));
    format!(
        "export PATH=/usr/local/bin:/usr/bin:/bin\n{}",
        exports.concat()
    )
}

#[test]
fn agents_have_what_the_login_shell_sets_up() {
    let mut desktop = Desktop::new();
    let work = Work::without_environment(&desktop);
    let _mia = start(&mut desktop, "/bin/bash", &profile(&work));
    work.begins();
}

#[test]
fn a_profile_may_talk_ask_and_leave_something_running() {
    let mut desktop = Desktop::new();
    let work = Work::without_environment(&desktop);
    let noise = "
        for i in {1..20000}; do echo \"PATH=/nowhere $i\"; echo oops >&2; done
        read -r answer
        sleep 1000 &
        cd /
        set -o noclobber
    ";
    let profile = profile(&work) + noise;
    let mia = start(&mut desktop, "/bin/bash", &profile);
    work.begins();
    // mia is where it was started, and not where the profile went.
    let here = std::env::current_dir().unwrap();
    let there = fs::read_link(format!("/proc/{}/cwd", mia.id())).unwrap();
    assert_eq!(there, here);
}

#[test]
fn mia_does_not_wait_long_for_a_shell_that_gets_nowhere() {
    let cases = [
        ("/bin/bash", "sleep 1234.5"),
        ("/bin/bash", "exit 1"),
        ("/bin/nothing", ""),
    ];
    for (shell, profile) in cases {
        let mut desktop = Desktop::new();
        let mut mia = start(&mut desktop, shell, profile);
        desktop.set("PATH", "/usr/bin:/bin");
        desktop.sees_window();
        assert!(mia.is_running());
    }
    let left = Command::new("pgrep").args(["-fx", "sleep 1234.5"]).status();
    assert_eq!(left.unwrap().code(), Some(1), "the shell goes on");
}

#[test]
fn in_a_terminal_the_shell_is_not_asked() {
    let mut desktop = Desktop::new();
    let asked = desktop.home().join("asked");
    let shell = desktop.home().join("shell");
    // Whoever runs a command with it, as `script` does below, gets a shell that works.
    let program = format!(
        "#!/bin/sh\n[ \"$1\" = -c ] || touch '{}'\nexec /bin/sh \"$@\"\n",
        asked.display()
    );
    fs::write(&shell, program).unwrap();
    let made = Command::new("chmod").arg("+x").arg(&shell).status();
    assert!(made.unwrap().success());
    desktop.set("SHELL", text(&shell));

    // `script` runs it on a terminal.
    let mia = env!("CARGO_BIN_EXE_mia");
    let mut terminal = desktop.command("script");
    let mut terminal = terminal.args(["-qec", mia, "/dev/null"]).spawn().unwrap();
    desktop.sees_window();
    assert!(!asked.exists());
    assert!(desktop.start(&["quit"]).ends().success());
    assert!(terminal.wait().unwrap().success());
}

#[test]
fn nothing_of_the_environment_is_written_down() {
    let mut desktop = Desktop::new();
    let mut mia = start(&mut desktop, "/bin/bash", "export TOKEN=not-for-others");
    desktop.set("PATH", "/usr/bin:/bin");
    desktop.sees_window();
    mia.signal("TERM");
    assert!(mia.ends().success());
    let found = Command::new("grep")
        .args(["-r", "not-for-others"])
        .arg(desktop.data())
        .output();
    assert_eq!(found.unwrap().status.code(), Some(1));
}
