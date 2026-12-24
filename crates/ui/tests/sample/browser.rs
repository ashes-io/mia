//! A browser that does what a test tells it to.

use std::{any::Any, cell::RefCell, rc::Rc};

use gpui_kit::{App, Task};
use mia_browser::{DownloadError, Fetched, NoBrowser, Program, Source};
use mia_ui::Browser;

#[derive(Clone)]
pub struct Scripted(Rc<Script>);

/// Takes in how far a download is.
type Tell = Box<dyn FnMut(Fetched) + Send>;

struct Script {
    found: RefCell<Result<Program, NoBrowser>>,
    download: RefCell<Option<Tell>>,
    /// What there is in place of the downloaded copy.
    newer: RefCell<Result<Option<String>, DownloadError>>,
}

pub fn chrome() -> Program {
    Program {
        path: "/usr/bin/google-chrome-stable".into(),
        source: Source::Installed,
    }
}

/// A copy that mia has downloaded.
pub fn downloaded(version: &str) -> Program {
    Program {
        path: format!("/home/you/.local/share/mia/browser/{version}/chrome").into(),
        source: Source::Downloaded {
            version: version.into(),
        },
    }
}

impl Default for Scripted {
    fn default() -> Self {
        Self(Rc::new(Script {
            found: RefCell::new(Ok(chrome())),
            download: RefCell::default(),
            newer: RefCell::new(Ok(None)),
        }))
    }
}

impl Scripted {
    pub fn finds(&self, found: Result<Program, NoBrowser>) {
        *self.0.found.borrow_mut() = found;
    }

    pub fn offers(&self, newer: Result<Option<String>, DownloadError>) {
        *self.0.newer.borrow_mut() = newer;
    }

    /// The download is this far now. False if nobody waits for it.
    pub fn fetches(&self, fetched: Fetched) -> bool {
        let mut download = self.0.download.borrow_mut();
        download.as_mut().map(|tell| tell(fetched)).is_some()
    }
}

impl Browser for Scripted {
    fn find(&self) -> Result<Program, NoBrowser> {
        self.0.found.borrow().clone()
    }

    fn download(&self, tell: Tell) -> Box<dyn Any> {
        self.0.download.replace(Some(tell));
        Box::new(Under(self.0.clone()))
    }

    fn check(&self, _: &mut App) -> Task<Result<Option<String>, DownloadError>> {
        Task::ready(self.0.newer.borrow().clone())
    }
}

/// A download under way.
struct Under(Rc<Script>);

impl Drop for Under {
    fn drop(&mut self) {
        self.0.download.take();
    }
}
