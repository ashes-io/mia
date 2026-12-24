//! What mia says when it cannot do what the user wants, and what they can do about it.

use std::{
    fmt::{self, Display, Formatter},
    io::{self, IsTerminal as _},
};

use mia_language::Language;
use notify_rust::{Hint, Notification};

/// Why there is no window. What is quoted is in the words of the system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Complaint {
    /// mia was started where no desktop is.
    NoDesktop,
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
        eprintln!("mia: {self}");
        if io::stderr().is_terminal() {
            return;
        }
        let _ = Notification::new()
            .appname("mia")
            .summary(Language::of_system().cannot_open_window())
            .body(&self.to_string())
            .icon("mia")
            .hint(Hint::DesktopEntry("mia".into()))
            .show();
    }
}

impl Display for Complaint {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let l = Language::of_system();
        match self {
            Self::NoDesktop => f.write_str(l.no_desktop()),
            Self::ClosedDesktop(reason) => f.write_str(&l.closed_desktop(reason)),
            Self::NoGraphics(reason) => f.write_str(&l.no_graphics(reason)),
            Self::Other(reason) => f.write_str(reason),
        }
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
