//! mia's service: everything that mia does whether a window is open or not. It draws nothing and
//! needs no display.
//!
//! There is one for each data folder. Whoever wants something of mia makes a [`Call`]: the service
//! has a window that is open do it, or lets the caller open one. [`start`] starts the service if
//! none runs, away from the window, the terminal and the desktop that wanted it.

mod crash;
mod debug;
mod desktop;
mod ending;
mod life;
mod mia;
mod noticeboard;
mod notices;
mod shell;
mod start;
mod tray;

use std::path::PathBuf;

use mia_bridge::DebugQuestion;
use mia_domain::{Matter, RemoteChange, RemoteStatus};
use serde::{Deserialize, Serialize};

pub use self::{
    crash::{left_behind, watch as watch_for_crashes},
    debug::Witness,
    desktop::{Desktop, forget_tokens},
    life::run,
    mia::Mia,
    noticeboard::{Noticeboard, show_notice},
    notices::Notice,
    shell::{become_shell, tell},
    start::{become_service, launch, start},
};

/// What someone wants who starts mia.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    /// To see mia's window, with this folder as a project.
    Show { folder: Option<PathBuf> },
    /// To see mia's window with what a notice is about, or with everything that needs them.
    Follow(Option<Matter>),
    /// To have it end.
    Quit,
    /// To see how access from other computers stands.
    RemoteStatus,
    /// To change access from other computers without opening a window.
    ChangeRemote(RemoteChange),
}

/// What a program says to the service that has no window of mia.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Call {
    pub wish: Wish,
    /// Where the user is.
    pub desktop: Desktop,
}

/// What the service says to a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reaction {
    Done,
    /// It takes a window, and none is open. The caller opens one and sees to this wish there. It
    /// may be another one than theirs, if the service had them start.
    OpenWindow(Wish),
    /// How access from other computers stands now, or why that could not be changed.
    Remote(Result<RemoteStatus, String>),
}

/// What the service says to a window.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Word {
    /// mia ends. What the window has to say before it closes is still heard.
    Close,
    /// The user has called for this where a window of mia is open.
    Called(Call),
    /// The user's login shell with this name has not told its environment.
    SilentShell(String),
    /// Whoever debugs mia wants something of its window. The window replies with a
    /// [`ToolResult`](mia_bridge::ToolResult).
    Debug(DebugQuestion),
    /// Something has begun to need the user, so a window on another computer shows it on its own
    /// desktop.
    Notice {
        title: String,
        body: String,
        about: Option<Matter>,
    },
}

/// What a window says to the service, beside what the user wants of the engine.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Request {
    /// The user has decided that mia ends.
    Quit,
    /// Whether the user looks at the window from now on.
    IsSeen(bool),
    /// How access from other computers stands right now.
    RemoteStatus,
    /// Changes access from other computers and returns how it stands now.
    ChangeRemote(RemoteChange),
    /// Takes the text of the service's last crash report, if there is one not yet told.
    TakeCrashReport,
}
