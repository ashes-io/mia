use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui_kit::{App, ClipboardItem, Context, Entity, EventEmitter, Task};
use mia_browser::{Control, Event, Page, PageId, Refusal, Size};
use mia_domain::{Refused, SessionId};

use super::{Browser, BrowserView};

/// The pages of all sessions, and which of them the user looks at. It passes on every event of
/// the browser once it has taken it in.
pub struct Web {
    browser: Rc<dyn Browser>,
    is_here: bool,
    sessions: HashMap<SessionId, Pages>,
    _watching: Task<()>,
}

/// The pages of one session.
#[derive(Default)]
struct Pages {
    /// Oldest first.
    open: Vec<Page>,
    /// The one in front, which is always one of them.
    front: Option<PageId>,
    /// The one that comes to the front as soon as it is among them.
    wanted: Option<PageId>,
    opening: Option<Task<()>>,
    /// Why the last page the user wanted could not be opened.
    refusal: Option<Refusal>,
    /// The address that was in front when the browser died.
    lost: Option<String>,
    notes: Vec<Note>,
}

/// Something that happened beside a page, which stays until the user has seen it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// A page has given this file.
    Downloaded(PathBuf),
    /// A page wants to open this address, which is none of the browser's.
    LedOut(String),
}

impl EventEmitter<Event> for Web {}

impl Web {
    pub fn new(browser: Rc<dyn Browser>, is_here: bool, cx: &mut Context<Self>) -> Self {
        Self {
            _watching: browser.watch(cx.weak_entity(), cx),
            browser,
            is_here,
            sessions: HashMap::new(),
        }
    }

    pub fn is_here(&self) -> bool {
        self.is_here
    }

    pub fn read_download(
        web: &Entity<Self>,
        session: SessionId,
        path: &Path,
        cx: &mut App,
    ) -> Task<Result<Vec<u8>, Refused>> {
        let browser = web.read(cx).browser.clone();
        browser.read_download(session, path, cx)
    }

    /// Takes in what has happened in the browser.
    pub fn hear(&mut self, event: Event, cx: &mut Context<Self>) {
        match &event {
            // These concern only whoever shows the page.
            Event::Drawn(_) | Event::Pressed(..) | Event::Menu(..) => return cx.emit(event),
            Event::Pages(session) | Event::HandedBack(session, _) => self.refresh(*session),
            Event::Opened(session, page) => {
                self.refresh(*session);
                // No agent takes away a page that the user works on.
                let is_agents = |page: &Page| page.control == Control::Agent;
                let is_free = self.front(*session).is_none_or(is_agents);
                if is_free || self.find(*page).is_some_and(|(_, page)| !is_agents(page)) {
                    self.bring_to_front(*session, *page);
                }
            }
            Event::HandedOver(session, page, _) => {
                self.refresh(*session);
                self.bring_to_front(*session, *page);
            }
            Event::Downloaded(session, file) => {
                let pages = self.sessions.entry(*session).or_default();
                pages.notes.push(Note::Downloaded(file.clone()));
            }
            Event::LedOut(page, address) => {
                let owner = (self.sessions.values_mut())
                    .find(|pages| pages.open.iter().any(|open| open.id == *page));
                if let Some(pages) = owner {
                    pages.notes.push(Note::LedOut(address.clone()));
                }
            }
            Event::Copied(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            }
            Event::Died => {
                for pages in self.sessions.values_mut() {
                    let front = pages.front.take();
                    let front = pages.open.iter().find(|page| Some(page.id) == front);
                    pages.lost = front.map(|page| page.address.clone());
                    pages.open.clear();
                }
            }
        }
        cx.emit(event);
        cx.notify();
    }

    fn refresh(&mut self, session: SessionId) {
        let open = self.browser.pages(session);
        let pages = self.sessions.entry(session).or_default();
        let is_open = |id| open.iter().any(|page: &Page| page.id == id);
        if !pages.front.is_some_and(is_open) {
            let gone = pages
                .open
                .iter()
                .position(|page| Some(page.id) == pages.front);
            let opener = gone.and_then(|nth| pages.open[nth].opener);
            // Where the user came from, or else the neighbour.
            let next = opener.filter(|id| is_open(*id));
            let beside = gone.unwrap_or_default().min(open.len().saturating_sub(1));
            pages.front = next.or_else(|| open.get(beside).map(|page| page.id));
        }
        if !open.is_empty() {
            pages.lost = None;
        }
        pages.open = open;
        pages.bring_the_wanted();
    }

    /// The pages of a session, oldest first.
    pub fn pages(&self, session: SessionId) -> &[Page] {
        self.sessions
            .get(&session)
            .map_or(&[], |pages| pages.open.as_slice())
    }

    /// The page of a session that is in front of the others.
    pub fn front(&self, session: SessionId) -> Option<&Page> {
        let pages = self.sessions.get(&session)?;
        pages.open.iter().find(|page| Some(page.id) == pages.front)
    }

    /// A page and whose it is. `None` if it has gone.
    pub fn find(&self, page: PageId) -> Option<(SessionId, &Page)> {
        self.sessions.iter().find_map(|(session, pages)| {
            let found = pages.open.iter().find(|open| open.id == page)?;
            Some((*session, found))
        })
    }

    pub fn show(&mut self, session: SessionId, page: PageId, cx: &mut Context<Self>) {
        self.bring_to_front(session, page);
        cx.notify();
    }

    fn bring_to_front(&mut self, session: SessionId, page: PageId) {
        let pages = self.sessions.entry(session).or_default();
        pages.wanted = Some(page);
        pages.bring_the_wanted();
    }

    /// Opens a page for the user, and brings it to the front. Without an address it is empty.
    pub fn open(&mut self, session: SessionId, address: Option<&str>, cx: &mut Context<Self>) {
        let opened = self.browser.open(session, address, cx);
        let pages = self.sessions.entry(session).or_default();
        pages.refusal = None;
        pages.opening = Some(cx.spawn(async move |web, cx| {
            let opened = opened.await;
            web.update(cx, |web, cx| {
                web.refresh(session);
                let pages = web.sessions.entry(session).or_default();
                pages.opening = None;
                match opened {
                    Ok(page) => web.bring_to_front(session, page),
                    Err(refusal) => pages.refusal = Some(refusal),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Whether a page is about to open that the user wants. The browser may have to start first.
    pub fn is_opening(&self, session: SessionId) -> bool {
        let pages = self.sessions.get(&session);
        pages.is_some_and(|pages| pages.opening.is_some())
    }

    /// Why the last page that the user wanted could not be opened.
    pub fn refusal(&self, session: SessionId) -> Option<&Refusal> {
        self.sessions.get(&session)?.refusal.as_ref()
    }

    /// What was refused may work now.
    pub fn forget_refusals(&mut self, cx: &mut Context<Self>) {
        self.sessions
            .values_mut()
            .for_each(|pages| pages.refusal = None);
        cx.notify();
    }

    /// The address that was in front when the browser ended by accident.
    pub fn lost(&self, session: SessionId) -> Option<&str> {
        self.sessions.get(&session)?.lost.as_deref()
    }

    /// What has happened beside the pages of a session, the last of it first.
    pub fn notes(&self, session: SessionId) -> impl Iterator<Item = &Note> {
        let pages = self.sessions.get(&session);
        pages.into_iter().flat_map(|pages| pages.notes.iter().rev())
    }

    pub fn dismiss(&mut self, session: SessionId, note: &Note, cx: &mut Context<Self>) {
        if let Some(pages) = self.sessions.get_mut(&session) {
            pages.notes.retain(|other| other != note);
        }
        cx.notify();
    }

    pub fn close(&self, page: PageId) {
        self.browser.close(page);
    }

    /// Lets the agent act on a page again.
    pub fn hand_back(&self, page: PageId) {
        self.browser.hand_back(page);
    }

    /// Puts a page in front of the user. `None` if it has gone.
    pub fn view(
        web: &Entity<Self>,
        page: PageId,
        size: Size,
        cx: &mut App,
    ) -> Option<Box<dyn BrowserView>> {
        let browser = web.read(cx).browser.clone();
        browser.view(page, size, web.downgrade(), cx)
    }
}

impl Pages {
    fn bring_the_wanted(&mut self) {
        let is_open = |page: &PageId| self.open.iter().any(|open| open.id == *page);
        if let Some(page) = self.wanted.filter(is_open) {
            self.front = Some(page);
            self.wanted = None;
        }
    }
}
