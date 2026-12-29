//! Programs on terminals: each runs on a PTY of its own, and its screen is kept up to date here.
//! Nothing in this crate draws, so programs keep running while no window is open.

mod events;
mod input;
mod keys;
mod likeness;
mod palette;
mod pump;
mod reader;
mod relay;
mod screen;
#[cfg(unix)]
mod session;
mod status;
mod terminal;
mod view;

pub use events::{Event, Events};
pub use input::{Hold, MouseAction, MouseButton, NoBracketedPaste, Position, Typed};
pub use keys::{Key, KeyAction, KeyPress, Modifiers};
pub use palette::{Palette, Rgb};
pub use pump::Exit;
pub use relay::{Act, Mirror, Relay};
pub use screen::{Cell, Cursor, CursorShape, Screen, Style, Underline};
pub use status::{Need, State, Status};
pub use terminal::{Command, Size, Terminal};
pub use view::{Direction, Half, Link, Scroll, SelectionKind};
