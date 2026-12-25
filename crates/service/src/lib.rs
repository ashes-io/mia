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
use mia_domain::Matter;
use serde::{Deserialize, Serialize};

use self::notices::Notice;

pub use self::{
    crash::{left_behind, watch as watch_for_crashes},
    debug::Witness,
    desktop::{Desktop, forget_tokens},
    life::run,
    mia::Mia,
    noticeboard::show_notice,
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
}

/// What a window says to the service, beside what the user wants of the engine.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Request {
    /// The user has decided that mia ends.
    Quit,
    /// Whether the user looks at the window from now on.
    IsSeen(bool),
}
