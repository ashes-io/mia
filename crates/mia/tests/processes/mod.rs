//! The programs that run beside the tests.

use std::{fs, path::Path, process::Command};

/// Kills everything that works in this folder, without giving it time for anything.
pub fn kill_all_in(folder: &Path) {
    let mut killed = 0;
    for process in fs::read_dir("/proc").unwrap().flatten() {
        if fs::read_link(process.path().join("cwd")).is_ok_and(|cwd| cwd == folder) {
            let id = process.file_name().into_string().unwrap();
            let kill = Command::new("kill").args(["-9", &id]).status();
            killed += i32::from(kill.unwrap().success());
        }
    }
    assert!(killed > 0, "nothing runs in {}", folder.display());
}
