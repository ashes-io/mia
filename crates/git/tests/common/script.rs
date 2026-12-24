//! Programs that a test makes itself, to run them or to have them run.

use std::{fs, path::Path, process::Command};

/// Makes a program of these commands for the shell.
///
/// Another process writes the file. If this one did, whatever another test starts at that moment
/// would inherit it open for writing, and the system runs no program that somebody writes to.
pub fn write(path: &Path, commands: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let written = Command::new("/bin/sh")
        .args([
            "-c",
            r#"printf '#!/bin/sh\n%s\n' "$1" > "$0" && /bin/chmod 755 "$0""#,
        ])
        .arg(path)
        .arg(commands)
        .status();
    assert!(written.unwrap().success());
}
