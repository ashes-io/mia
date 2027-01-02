//! The service's browser, as a window has it.

use std::{collections::BTreeMap, mem, path::Path};

use mia_browser::{
    DownloadError, Event, Fetched, NoBrowser, PageId, Program, Refusal, Screen, Size,
};
use mia_domain::{Refused, SessionId};
use mia_news::{Answer, Follower};

use super::{Service, last};
use crate::{
    PageView,
    questions::{Ask, AskBrowser, Browsed, Pages},
};

/// What has happened in the browser, in this order, and which pages there are now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Browsing {
    /// All but what a [view](Service::view) tells, and that pages are others than before. What
    /// happens while the service is away is lost, except that the browser has died with it.
    pub events: Vec<Event>,
    /// Those of all sessions that have any, each oldest first.
    pub pages: BTreeMap<SessionId, Vec<mia_browser::Page>>,
}

impl Service {
    /// Follows the browser.
    pub fn browsing(&self) -> Follower<Browsing> {
        let mut pages = Pages::new();
        self.0
            .follow(Ask::Browser(AskBrowser::Browsing), move |said, feed| {
                let (event, now) = match serde_json::from_slice(said) {
                    Ok(Browsed::Changed(event, now)) => (event, now),
                    // It may be another service, and then the browser went with the last one.
                    Ok(Browsed::Anew(now)) => {
                        ((!pages.is_empty()).then_some(Event::Died), Some(now))
                    }
                    Err(_) => return false,
                };
                pages = now.unwrap_or_else(|| mem::take(&mut pages));
                feed.tell(|news: &mut Option<Browsing>| {
                    let news = news.get_or_insert_default();
                    news.events.extend(event);
                    news.pages.clone_from(&pages);
                })
            })
    }

    /// Opens what the user typed as an address, or an empty page.
    pub fn open_page(
        &self,
        session: SessionId,
        address: Option<String>,
    ) -> Answer<Result<PageId, Refusal>> {
        self.0.ask(
            Ask::Browser(AskBrowser::OpenPage { session, address }),
            Refused::Unknown,
        )
    }

    pub fn close_page(&self, page: PageId) -> Answer<()> {
        self.0
            .ask(Ask::Browser(AskBrowser::ClosePage(page)), Refused::Unknown)
    }

    /// Lets the agent act on a page again.
    pub fn hand_back_page(&self, page: PageId) -> Answer<()> {
        self.0
            .ask(Ask::Browser(AskBrowser::HandBack(page)), Refused::Unknown)
    }

    /// Puts a page in front of the user. Its screens end when either end is gone, and at once if
    /// there is no such page.
    pub fn view(&self, page: PageId, size: Size) -> (PageView, Follower<Screen>) {
        let line = self.0.clone();
        let may_share = line.may_share;
        PageView::open(page, size, may_share, move || (line.dial_page)())
    }

    /// The browser that would be used now.
    pub fn browser_program(&self) -> Answer<Result<Program, NoBrowser>> {
        self.look(Ask::Browser(AskBrowser::BrowserProgram))
    }

    /// The version of a browser that is newer than the downloaded copy, if there is one.
    pub fn newer_browser(&self) -> Answer<Result<Option<String>, DownloadError>> {
        self.look(Ask::Browser(AskBrowser::NewerBrowser))
    }

    /// Downloads a browser, and tells how far that is. All windows share one download. It ends
    /// when the last one that follows it stops doing so, but goes on when a window closes.
    pub fn download_browser(&self) -> Follower<Result<Fetched, Refused>> {
        self.0
            .follow(Ask::Browser(AskBrowser::DownloadBrowser), last)
    }

    /// Reads the bytes of a file that a page of `session` has downloaded on the service.
    pub fn read_download(&self, session: SessionId, path: &Path) -> Answer<Vec<u8>> {
        self.look(Ask::Browser(AskBrowser::ReadDownload {
            session,
            path: path.to_owned(),
        }))
    }
}
