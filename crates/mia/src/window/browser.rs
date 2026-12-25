//! The service's browser, as the window has it.

use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::{App, Task, WeakEntity};
use mia_browser::{
    DownloadError, Event, Fetched, Go, Input, NoBrowser, Page, PageId, Program, Refusal, Screen,
    Size,
};
use mia_domain::{Refused, SessionId};
use mia_link::{Browsing, PageView};
use mia_ui::{Browser, BrowserView, TellFetched, Web};

use super::Link;

type Pages = BTreeMap<SessionId, Vec<Page>>;

pub struct Linked {
    link: Rc<Link>,
    /// Those of all sessions, as the service has last told them.
    pages: Rc<RefCell<Pages>>,
}

impl Linked {
    pub fn new(link: Rc<Link>) -> Self {
        let pages = Rc::default();
        Self { link, pages }
    }
}

impl Browser for Linked {
    fn watch(&self, web: WeakEntity<Web>, cx: &mut App) -> Task<()> {
        let (mut browsing, known) = (self.link.service.browsing(), self.pages.clone());
        cx.spawn(async move |cx| {
            while let Some(Browsing { events, pages }) = browsing.next().await {
                let others = differing(&pages, &known.borrow());
                known.replace(pages);
                let events = events
                    .into_iter()
                    .chain(others.into_iter().map(Event::Pages));
                let heard = web.update(cx, |web, cx| events.for_each(|it| web.hear(it, cx)));
                if heard.is_err() {
                    break;
                }
            }
        })
    }

    fn pages(&self, session: SessionId) -> Vec<Page> {
        let pages = self.pages.borrow();
        pages.get(&session).cloned().unwrap_or_default()
    }

    fn open(
        &self,
        session: SessionId,
        address: Option<&str>,
        cx: &mut App,
    ) -> Task<Result<PageId, Refusal>> {
        let address = address.map(str::to_owned);
        let opened = self.link.service.open_page(session, address);
        cx.spawn(async move |_| opened.get().await.unwrap_or(Err(Refusal::BrowserEnded)))
    }

    fn close(&self, page: PageId) {
        drop(self.link.service.close_page(page));
    }

    fn hand_back(&self, page: PageId) {
        drop(self.link.service.hand_back_page(page));
    }

    fn view(
        &self,
        page: PageId,
        size: Size,
        web: WeakEntity<Web>,
        cx: &mut App,
    ) -> Option<Box<dyn BrowserView>> {
        let (view, mut screens) = self.link.service.view(page, size);
        let screen = Rc::<RefCell<Screen>>::default();
        let shown = screen.clone();
        let following = cx.spawn(async move |cx| {
            while let Some(now) = screens.next().await {
                shown.replace(now);
                let heard = web.update(cx, |web, cx| web.hear(Event::Drawn(page), cx));
                if heard.is_err() {
                    break;
                }
            }
        });
        Some(Box::new(LinkedView {
            view,
            screen,
            _following: following,
        }))
    }

    fn find(&self, cx: &mut App) -> Task<Option<Result<Program, NoBrowser>>> {
        let found = self.link.service.browser_program();
        cx.spawn(async move |_| found.get().await.ok())
    }

    fn download(&self, tell: TellFetched, cx: &mut App) -> Task<()> {
        let mut news = self.link.service.download_browser();
        cx.spawn(async move |cx| {
            while let Some(fetched) = news.next().await {
                let fetched = fetched.unwrap_or_else(|why| Fetched::Done(Err(unreachable(why))));
                cx.update(|cx| tell(fetched, cx));
            }
        })
    }

    fn check(&self, cx: &mut App) -> Task<Result<Option<String>, DownloadError>> {
        let newer = self.link.service.newer_browser();
        cx.spawn(async move |_| newer.get().await.map_err(unreachable)?)
    }

    fn read_download(
        &self,
        session: SessionId,
        path: &Path,
        cx: &mut App,
    ) -> Task<Result<Vec<u8>, Refused>> {
        let read = self.link.service.read_download(session, path);
        cx.spawn(async move |_| read.get().await)
    }
}

/// The service is, and so is what it would download.
fn unreachable(why: Refused) -> DownloadError {
    DownloadError::Unreachable(why.to_string())
}

/// The sessions whose pages are not the same.
fn differing(some: &Pages, others: &Pages) -> BTreeSet<SessionId> {
    let sessions = some.keys().chain(others.keys());
    let is_other = |session: &&SessionId| some.get(session) != others.get(session);
    sessions.filter(is_other).copied().collect()
}

/// One page in front of the user.
struct LinkedView {
    view: PageView,
    /// The last one that has come.
    screen: Rc<RefCell<Screen>>,
    _following: Task<()>,
}

impl BrowserView for LinkedView {
    fn resize(&self, size: Size) {
        self.view.resize(size);
    }

    fn screen(&self) -> Screen {
        self.screen.borrow().clone()
    }

    fn input(&self, input: Input) {
        self.view.input(input);
    }

    fn offer(&self, text: String) {
        self.view.offer(text);
    }

    fn go(&self, to: Go) {
        self.view.go(to);
    }

    fn take_control(&self) {
        self.view.take_control();
    }

    fn answer(&self, accept: bool, text: Option<String>) {
        self.view.answer(accept, text);
    }

    fn give_files(&self, files: &[PathBuf]) {
        self.view.give_files(files.to_vec());
    }
}
