//! What the window needs from the rest of mia.

use gpui_kit::{App, Task, WeakEntity};
use mia_domain::{Command, Refused, SessionId};

use crate::Closeup;

/// The mia behind the window. The window shows what it is told through
/// [`MainWindow::show`](crate::MainWindow::show) and asks for the rest here.
pub trait Host: 'static {
    /// Does what the user wants done. What comes of it is shown like any other change.
    fn send(&self, command: Command, cx: &mut App) -> Task<Result<(), Refused>>;

    /// Lets a closeup [hear](Closeup::hear) how things are in a session, and then whatever is new
    /// there, until the task is dropped.
    fn watch(&self, session: SessionId, closeup: WeakEntity<Closeup>, cx: &mut App) -> Task<()>;
}
