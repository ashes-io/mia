//! The browser that agents and the user see pages with. [`Web`] knows the pages of each session,
//! [`PageCanvas`] shows what one of them draws and passes on what the user does. [`BrowserProgram`]
//! knows which browser there is, and [`browser_setup`] shows it and lets the user get another.

mod canvas;
mod keys;
mod layers;
mod program;
mod web;

use std::path::{Path, PathBuf};

use gpui_kit::{App, SharedString, Task, WeakEntity};
use mia_browser::{
    DownloadError, Fetched, Go, Input, NoBrowser, Page, PageId, Program, Refusal, Screen, Size,
};
use mia_domain::{Refused, SessionId};

use crate::Language;

pub use canvas::PageCanvas;
pub(crate) use canvas::init;
pub use program::{BrowserProgram, browser_setup};
pub(crate) use program::{LookedAgain, no_browser};
pub use web::{Note, Web};

/// Hears how far a download is.
pub type TellFetched = Box<dyn Fn(Fetched, &mut App)>;

/// The browser behind the window. [`mia_browser::Browser`] says in more words what each of these
/// does.
pub trait Browser: 'static {
    /// Lets `web` [hear](Web::hear) all that happens in the browser until the task is dropped.
    fn watch(&self, web: WeakEntity<Web>, cx: &mut App) -> Task<()>;

    fn pages(&self, session: SessionId) -> Vec<Page>;

    fn open(
        &self,
        session: SessionId,
        address: Option<&str>,
        cx: &mut App,
    ) -> Task<Result<PageId, Refusal>>;

    fn close(&self, page: PageId);

    fn hand_back(&self, page: PageId);

    /// `web` hears whenever the page has [drawn](mia_browser::Event::Drawn) something.
    fn view(
        &self,
        page: PageId,
        size: Size,
        web: WeakEntity<Web>,
        cx: &mut App,
    ) -> Option<Box<dyn BrowserView>>;

    /// The browser that would be used now, or why there is none. `None` if nobody can say so at
    /// this moment.
    fn find(&self, cx: &mut App) -> Task<Option<Result<Program, NoBrowser>>>;

    /// Dropping the task ends the download.
    fn download(&self, tell: TellFetched, cx: &mut App) -> Task<()>;

    /// The version that is newer than the downloaded copy, if there is one.
    fn check(&self, cx: &mut App) -> Task<Result<Option<String>, DownloadError>>;

    /// Reads the bytes of a file that a page of `session` has downloaded.
    fn read_download(
        &self,
        _session: SessionId,
        path: &Path,
        _cx: &mut App,
    ) -> Task<Result<Vec<u8>, Refused>> {
        Task::ready(std::fs::read(path).map_err(|e| Refused::Unreadable(e.to_string())))
    }
}

/// One page in front of the user, which draws while this lives. [`mia_browser::View`] is one, and
/// its documentation says what each of these does.
pub trait BrowserView {
    fn resize(&self, size: Size);
    fn screen(&self) -> Screen;
    fn input(&self, input: Input);
    fn offer(&self, text: String);
    fn go(&self, to: Go);
    fn take_control(&self);
    fn answer(&self, accept: bool, text: Option<String>);
    fn give_files(&self, files: &[PathBuf]);
}

/// Nothing was opened in the page. It has an address all the same, which says nothing.
pub(crate) fn is_empty(page: &Page) -> bool {
    page.address == "about:blank" || page.address.is_empty()
}

impl Language {
    pub fn page_name(self, page: &Page) -> SharedString {
        match (page.title.is_empty(), is_empty(page)) {
            (false, _) => page.title.clone().into(),
            (true, false) => page.address.clone().into(),
            (true, true) => self.new_page().into(),
        }
    }
}
