//! What a window asks about the browser.

use std::{collections::BTreeMap, path::PathBuf};

use mia_browser::{Event, Page, PageId};
use mia_domain::{SessionId, any_path};
use serde::{Deserialize, Serialize};

/// What the browser is asked, or has to do.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum AskBrowser {
    /// Answered again and again.
    Browsing,
    OpenPage {
        session: SessionId,
        address: Option<String>,
    },
    ClosePage(PageId),
    HandBack(PageId),
    BrowserProgram,
    NewerBrowser,
    /// Like `Browsing`.
    DownloadBrowser,
    ReadDownload {
        session: SessionId,
        #[serde(with = "any_path")]
        path: PathBuf,
    },
}

/// The pages of all sessions that have any, each oldest first.
pub type Pages = BTreeMap<SessionId, Vec<Page>>;

/// What is said about the browser.
#[derive(Serialize, Deserialize)]
pub enum Browsed {
    /// The first time.
    Anew(Pages),
    /// This has happened, or the pages are others since the last time.
    Changed(Option<Event>, Option<Pages>),
}
