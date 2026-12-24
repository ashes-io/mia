//! The browser that mia shows and that agents use: an unmodified Chrome or Chromium, its pages,
//! and what may be done with them. Nothing in this crate draws.
//!
//! [`Browser`] is what the engine holds. It knows which session a page belongs to, carries out
//! what agents ask for, and says no to what they may not do. [`View`] is one page in front of the
//! user. [`Programs`] finds the browsers of this machine and can download one.
//!
//! Everything a page says is untrusted: its title and address are display text, and its content
//! reaches an agent only in a field that is named so.

mod acting;
mod action;
mod address;
mod browser;
mod downloads;
mod duties;
mod events;
mod keys;
mod looking;
mod page;
mod pages;
mod program;
mod programs;
mod protocol;
mod refusal;
mod run;
mod session;
mod state;
mod tracked;
mod tree;
mod view;
mod visit;

pub use action::{Action, Answer};
pub use browser::Browser;
pub use events::{Event, Events};
pub use keys::Key;
pub use mia_display::{Button, Modifiers, Picture, Point, Pointer, Popup, Rect, Screen, Size};
pub use mia_domain::{PageId, Until};
pub use page::{Control, Dialog, DialogKind, Menu, Page, WantsFiles};
pub use program::{NoBrowser, Program, Source};
pub use programs::{DownloadError, Fetch, Fetched, Programs};
pub use refusal::Refusal;
pub use session::Rules;
pub use view::{Go, Input, View};

pub(crate) use mia_display::MenuKey;
