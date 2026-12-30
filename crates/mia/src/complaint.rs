//! What mia says when it cannot do what the user wants, and what they can do about it.

use std::{
    fmt::{self, Display, Formatter},
    io::{self, IsTerminal as _},
};

use mia_language::Language;

/// Why there is no window. What is quoted is in the words of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Complaint {
    /// mia was started where no desktop is.
    NoDesktop,
    /// Someone wants to quit where no desktop is, and has to be asked first.
    AtWork,
    /// Someone wants to debug a mia that was not started for that.
    NotDebugged,
    /// The desktop does not let mia in.
    ClosedDesktop(String),
    /// There is a desktop, but no way to draw on it.
    NoGraphics(String),
    /// It is said already how it is, or mia cannot say more than the system does.
    Other(String),
}

impl Complaint {
    pub fn other(error: impl Display) -> Self {
        Self::Other(error.to_string())
    }

    /// Tells whoever has started mia. Without a terminal they see it as a message of the desktop,
    /// if that can show one.
    pub fn tell(&self) {
        tell(
            Language::of_system().cannot_open_window(),
            &self.to_string(),
            true,
        );
    }
}

impl Display for Complaint {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let l = Language::of_system();
        match self {
            Self::NoDesktop => f.write_str(l.no_desktop()),
            Self::AtWork => f.write_str(l.quitting_cuts_off()),
            Self::NotDebugged => f.write_str(l.not_debugged()),
            Self::ClosedDesktop(reason) => f.write_str(&l.closed_desktop(reason)),
            Self::NoGraphics(reason) => f.write_str(&l.no_graphics(reason)),
            Self::Other(reason) => f.write_str(reason),
        }
    }
}

/// Tells the user why the window they want does not open yet.
pub fn tell_of_older_mia() {
    let l = Language::of_system();
    tell(l.opens_later(), l.older_mia_works(), false);
}

fn tell(title: &str, words: &str, modal: bool) {
    eprintln!("mia: {words}");
    if io::stderr().is_terminal() {
        return;
    }
    #[cfg(unix)]
    {
        let _ = modal;
        let _ = mia_service::show_notice(title, words);
    }
    #[cfg(windows)]
    if modal && !has_stderr() {
        show_error_dialog(title, words);
    }
}

#[cfg(windows)]
fn has_stderr() -> bool {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE},
    };
    #[expect(
        unsafe_code,
        reason = "Win32 standard handle inspection avoids modal dialogs when stderr is attached"
    )]
    // SAFETY: `GetStdHandle` takes a standard handle constant, and `GetFileType` is only called
    // on non-null, non-invalid handles.
    unsafe {
        let handle = GetStdHandle(STD_ERROR_HANDLE);
        !handle.is_null()
            && handle != INVALID_HANDLE_VALUE
            && GetFileType(handle) != FILE_TYPE_UNKNOWN
    }
}

#[cfg(windows)]
fn show_error_dialog(title: &str, words: &str) {
    use std::ptr;

    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let words: Vec<u16> = words.encode_utf16().chain(std::iter::once(0)).collect();
    #[expect(
        unsafe_code,
        reason = "Win32 MessageBoxW surfaces startup failures when launched without stderr"
    )]
    // SAFETY: `title` and `words` are NUL-terminated UTF-16 buffers that outlive the call, and a
    // null owner HWND opens an unowned top-level error dialog.
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            words.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

impl From<io::Error> for Complaint {
    fn from(error: io::Error) -> Self {
        Self::other(error)
    }
}

impl From<serde_json::Error> for Complaint {
    fn from(error: serde_json::Error) -> Self {
        Self::other(error)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn test_runner_has_stderr_attached() {
        assert!(has_stderr());
    }
}
