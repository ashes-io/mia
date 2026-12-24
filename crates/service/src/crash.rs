//! What mia leaves behind when it comes upon a mistake of its own, for the user to pass on.

use std::{
    backtrace::Backtrace,
    env::consts::{ARCH, OS},
    fs::{self, File},
    io::{self, IsTerminal as _, Write as _},
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    thread,
};

use jiff::Timestamp;

/// Written by the mia that runs now.
const REPORT: &str = "crash.txt";
/// Written by the one before, which the user has been told of.
const LAST_REPORT: &str = "last-crash.txt";

/// Has every panic from now on leave a report in `folder`. The first one of a run counts, because
/// others tend to follow from it.
pub fn watch(folder: &Path) {
    let usual = panic::take_hook();
    let folder = folder.to_owned();
    panic::set_hook(Box::new(move |info| {
        let report = report(info);
        // Whoever has started mia in a terminal may see all of it. What goes elsewhere is kept.
        match io::stderr().is_terminal() {
            true => usual(info),
            false => eprint!("{report}"),
        }
        let _ = mia_store::create_folder(&folder);
        if let Ok(mut file) = File::create_new(folder.join(REPORT)) {
            let _ = file.write_all(report.as_bytes());
        }
    }));
}

/// The report of the last run, if it left one that the user has not been told of.
pub fn left_behind(folder: &Path) -> Option<PathBuf> {
    let last = folder.join(LAST_REPORT);
    fs::rename(folder.join(REPORT), &last).ok()?;
    Some(last)
}

fn report(info: &PanicHookInfo) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let mut report = format!("mia {version} ({OS} {ARCH}) came upon a mistake of its own.\n\n");
    let mut line = |name: &str, what: &str| report += &format!("{name}: {what}\n");
    line("When", &Timestamp::now().to_string());
    if let Some(location) = info.location() {
        line("Where", &location.to_string());
    }
    line(
        "Thread",
        thread::current().name().unwrap_or("without a name"),
    );
    // Only what was written into the program. The rest may contain a part of the user's work.
    let what = info.payload().downcast_ref::<&'static str>();
    line(
        "What",
        what.unwrap_or(&"left out, because it may contain something of yours"),
    );
    report + &format!("\n{}\n", Backtrace::force_capture())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_where_a_panic_was_and_nothing_of_the_users_work() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(left_behind(folder.path()), None);
        watch(folder.path());
        let work = String::from("my secret");
        let first = thread::Builder::new().name("the first".into());
        first
            .spawn(move || panic!("{work}"))
            .unwrap()
            .join()
            .unwrap_err();
        let second = thread::spawn(|| panic!("what follows"));
        second.join().unwrap_err();
        let _ = panic::take_hook();

        let last = folder.path().join("last-crash.txt");
        assert_eq!(left_behind(folder.path()), Some(last.clone()));
        let report = fs::read_to_string(&last).unwrap();
        for words in [
            "crates/service/src/crash.rs:",
            "Thread: the first",
            "a_report_says_where",
        ] {
            assert!(report.contains(words), "no {words}: {report}");
        }
        for words in ["my secret", "what follows"] {
            assert!(!report.contains(words), "{report}");
        }
        // The user is told once.
        assert_eq!(left_behind(folder.path()), None);
    }
}
