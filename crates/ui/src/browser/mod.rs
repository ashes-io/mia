//! The browser that agents and the user see pages with. [`BrowserProgram`] knows which one there
//! is, and [`browser_setup`] shows it and lets the user get another.

mod program;
mod real;

use std::any::Any;

use gpui_kit::{App, Task};
use mia_browser::{DownloadError, Fetched, NoBrowser, Program};

pub use program::{BrowserProgram, browser_setup};

/// The browser behind the window. [`mia_browser::Browser`] is one, in an `Arc`; its documentation
/// says what each of these does.
pub trait Browser: 'static {
    /// The browser that would be used now.
    fn find(&self) -> Result<Program, NoBrowser>;

    /// `tell` is called on another thread. Dropping what this returns ends the download.
    fn download(&self, tell: Box<dyn FnMut(Fetched) + Send>) -> Box<dyn Any>;

    /// The version that is newer than the downloaded copy, if there is one.
    fn check(&self, cx: &mut App) -> Task<Result<Option<String>, DownloadError>>;
}
