//! A browser without pages of its own: it shows what it is given and notes what the user does.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use async_channel::{Receiver, Sender, unbounded};
use gpui_kit::{App, Task, WeakEntity};
use mia_browser::{
    Button, Control, DownloadError, Event, Fetched, Go, Input, NoBrowser, Page, PageId, Picture,
    Pointer, Program, Refusal, Screen, Size, Source,
};
use mia_domain::SessionId;
use mia_ui::{Browser, BrowserView, TellFetched, Web};

/// What the user has done with the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    Open(SessionId, Option<String>),
    Close(PageId),
    HandBack(PageId),
    Input(Input),
    Offer(String),
    Go(Go),
    TakeControl,
    Answer(bool, Option<String>),
    Give(Vec<PathBuf>),
}

#[derive(Clone)]
pub struct Scripted(Rc<Script>);

type Paint = fn(Size) -> Picture;

struct Script {
    pages: RefCell<HashMap<SessionId, Vec<Page>>>,
    screen: RefCell<Screen>,
    /// Draws every page as large as it is seen.
    paint: Cell<Option<Paint>>,
    done: RefCell<Vec<Did>>,
    found: RefCell<Result<Program, NoBrowser>>,
    /// Why no page opens.
    refuses: RefCell<Option<Refusal>>,
    /// A page is known a moment before it can be seen.
    is_ready: Cell<bool>,
    /// The page that is seen, and how large.
    seen: Cell<Option<(PageId, Size)>>,
    /// So many times something has begun to show a page.
    views: Cell<u32>,
    last: Cell<u32>,
    download: RefCell<Option<Sender<Fetched>>>,
    /// What there is in place of the downloaded copy.
    newer: RefCell<Result<Option<String>, DownloadError>>,
    events: (Sender<Event>, Receiver<Event>),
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

/// A page that an agent has opened.
pub fn page(id: u32, address: &str, title: &str) -> Page {
    Page {
        id: PageId(id),
        opener: None,
        address: address.into(),
        title: title.into(),
        loading: false,
        can_go_back: false,
        can_go_forward: false,
        control: Control::Agent,
        dialog: None,
        wants_files: None,
        crashed: false,
    }
}

impl Default for Scripted {
    fn default() -> Self {
        Self(Rc::new(Script {
            pages: RefCell::default(),
            screen: RefCell::default(),
            paint: Cell::default(),
            done: RefCell::default(),
            found: RefCell::new(Ok(chrome())),
            refuses: RefCell::default(),
            is_ready: Cell::new(true),
            seen: Cell::default(),
            views: Cell::default(),
            last: Cell::new(100),
            download: RefCell::default(),
            newer: RefCell::new(Ok(None)),
            events: unbounded(),
        }))
    }
}

impl Scripted {
    pub fn tell(&self, event: Event) {
        self.0.tell(event);
    }

    /// The agent opens a page.
    pub fn opens(&self, session: SessionId, page: Page) {
        let id = page.id;
        self.0.change(session, |pages| pages.push(page));
        self.tell(Event::Opened(session, id));
    }

    /// Something about a page is different now.
    pub fn turn(&self, page: PageId, change: impl FnOnce(&mut Page)) {
        self.0.turn(page, change);
    }

    /// Everything about the pages goes, as when the browser dies.
    pub fn dies(&self) {
        self.tell(Event::Died);
        for (session, _) in self.0.pages.take() {
            self.tell(Event::Pages(session));
        }
    }

    pub fn is_ready(&self, is_ready: bool) {
        self.0.is_ready.set(is_ready);
    }

    pub fn shows(&self, screen: Screen) {
        self.0.screen.replace(screen);
        if let Some((page, _)) = self.0.seen.get() {
            self.tell(Event::Drawn(page));
        }
    }

    pub fn paints(&self, paint: Paint) {
        self.0.paint.set(Some(paint));
    }

    pub fn finds(&self, found: Result<Program, NoBrowser>) {
        *self.0.found.borrow_mut() = found;
    }

    pub fn offers(&self, newer: Result<Option<String>, DownloadError>) {
        *self.0.newer.borrow_mut() = newer;
    }

    pub fn refuses(&self, refusal: Option<Refusal>) {
        self.0.refuses.replace(refusal);
    }

    /// The download is this far now. False if nobody waits for it.
    pub fn fetches(&self, fetched: Fetched) -> bool {
        let download = self.0.download.borrow();
        let is_told = |download: &Sender<_>| download.try_send(fetched).is_ok();
        download.as_ref().is_some_and(is_told)
    }

    /// The page that is seen, and how large.
    pub fn seen(&self) -> Option<(PageId, Size)> {
        self.0.seen.get()
    }

    /// What the user has done since this was last asked.
    pub fn done(&self) -> Vec<Did> {
        self.0.done.take()
    }
}

impl Script {
    fn tell(&self, event: Event) {
        self.events.0.try_send(event).expect("the script goes on");
    }

    fn note(&self, did: Did) {
        self.done.borrow_mut().push(did);
    }

    fn change(&self, session: SessionId, change: impl FnOnce(&mut Vec<Page>)) {
        change(self.pages.borrow_mut().entry(session).or_default());
        self.tell(Event::Pages(session));
    }

    fn turn(&self, page: PageId, change: impl FnOnce(&mut Page)) {
        let session = self.owner(page);
        self.change(session, |pages| {
            let page = pages.iter_mut().find(|it| it.id == page);
            change(page.expect("the page is open"));
        });
    }

    fn owner(&self, page: PageId) -> SessionId {
        let pages = self.pages.borrow();
        let is_its = |pages: &[Page]| pages.iter().any(|it| it.id == page);
        let owner = pages.iter().find(|(_, pages)| is_its(pages));
        *owner.expect("the page is open").0
    }
}

impl Browser for Scripted {
    fn watch(&self, web: WeakEntity<Web>, cx: &mut App) -> Task<()> {
        let events = self.0.events.1.clone();
        cx.spawn(async move |cx| {
            while let Ok(event) = events.recv().await {
                if web.update(cx, |web, cx| web.hear(event, cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn pages(&self, session: SessionId) -> Vec<Page> {
        let pages = self.0.pages.borrow();
        pages.get(&session).cloned().unwrap_or_default()
    }

    fn open(
        &self,
        session: SessionId,
        address: Option<&str>,
        _: &mut App,
    ) -> Task<Result<PageId, Refusal>> {
        let script = &self.0;
        script.note(Did::Open(session, address.map(str::to_owned)));
        if let Some(refusal) = script.refuses.borrow().clone() {
            return Task::ready(Err(refusal));
        }
        let id = script.last.get() + 1;
        script.last.set(id);
        let page = Page {
            control: Control::User { asked: None },
            ..page(id, address.unwrap_or("about:blank"), "")
        };
        script.change(session, |pages| pages.push(page));
        Task::ready(Ok(PageId(id)))
    }

    fn close(&self, page: PageId) {
        self.0.note(Did::Close(page));
        let session = self.0.owner(page);
        let change = |pages: &mut Vec<Page>| pages.retain(|it| it.id != page);
        self.0.change(session, change);
    }

    fn hand_back(&self, page: PageId) {
        self.0.note(Did::HandBack(page));
        self.0.turn(page, |page| page.control = Control::Agent);
        self.tell(Event::HandedBack(self.0.owner(page), page));
    }

    fn view(
        &self,
        page: PageId,
        size: Size,
        _: WeakEntity<Web>,
        _: &mut App,
    ) -> Option<Box<dyn BrowserView>> {
        if !self.0.is_ready.get() {
            return None;
        }
        self.0.seen.set(Some((page, size)));
        let nth = self.0.views.get() + 1;
        self.0.views.set(nth);
        let script = self.0.clone();
        Some(Box::new(Seen { script, page, nth }))
    }

    fn find(&self, _: &mut App) -> Task<Option<Result<Program, NoBrowser>>> {
        Task::ready(Some(self.0.found.borrow().clone()))
    }

    fn download(&self, tell: TellFetched, cx: &mut App) -> Task<()> {
        let (sender, news) = async_channel::unbounded();
        self.0.download.replace(Some(sender));
        cx.spawn(async move |cx| {
            while let Ok(fetched) = news.recv().await {
                cx.update(|cx| tell(fetched, cx));
            }
        })
    }

    fn check(&self, _: &mut App) -> Task<Result<Option<String>, DownloadError>> {
        Task::ready(self.0.newer.borrow().clone())
    }
}

struct Seen {
    script: Rc<Script>,
    page: PageId,
    nth: u32,
}

impl Seen {
    /// Whatever the user does takes control, except moving the mouse and turning the wheel.
    fn act(&self, did: Did) {
        let takes_control = match &did {
            Did::Input(Input::KeyUp(_)) | Did::Offer(_) => false,
            Did::Input(Input::Pointer(_, pointer, _)) => {
                matches!(
                    pointer,
                    Pointer::Press(Button::Left | Button::Middle | Button::Right)
                )
            }
            _ => true,
        };
        self.script.note(did);
        if takes_control {
            self.script.turn(self.page, |page| {
                if page.control == Control::Agent {
                    page.control = Control::User { asked: None };
                }
            });
        }
    }
}

impl BrowserView for Seen {
    fn resize(&self, size: Size) {
        self.script.seen.set(Some((self.page, size)));
    }

    fn screen(&self) -> Screen {
        let mut screen = self.script.screen.borrow().clone();
        if let (Some(paint), Some((_, size))) = (self.script.paint.get(), self.script.seen.get()) {
            screen.picture = Some(Arc::new(paint(size)));
        }
        screen
    }

    fn input(&self, input: Input) {
        self.act(Did::Input(input));
    }

    fn offer(&self, text: String) {
        self.act(Did::Offer(text));
    }

    fn go(&self, to: Go) {
        self.act(Did::Go(to));
    }

    fn take_control(&self) {
        self.act(Did::TakeControl);
    }

    fn answer(&self, accept: bool, text: Option<String>) {
        self.act(Did::Answer(accept, text));
        self.script.turn(self.page, |page| page.dialog = None);
    }

    fn give_files(&self, files: &[PathBuf]) {
        self.act(Did::Give(files.to_vec()));
        self.script.turn(self.page, |page| page.wants_files = None);
    }
}

impl Drop for Seen {
    fn drop(&mut self) {
        // Another view may have taken its place already.
        if self.script.views.get() == self.nth {
            self.script.seen.set(None);
        }
    }
}
