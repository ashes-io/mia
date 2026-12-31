//! What is known about the pages of a running browser, kept in step with what it reports.

use std::collections::{BTreeMap, HashMap};

use mia_display::WindowId;
use mia_domain::SessionId;
use serde_json::Value;

use crate::{
    Control, Menu, Page, PageId, Refusal,
    protocol::{BLANK, Event, Link, Progress, Target},
    tracked::Tracked,
};

#[derive(Default)]
pub struct State {
    pub pages: BTreeMap<PageId, Tracked>,
    /// The window that has just asked to be smaller.
    pub asking: Option<WindowId>,
    /// The page that each window shows. Those that a page opens beside it share its window.
    pub fronts: HashMap<WindowId, PageId>,
    /// The pages that the user views, for each window the one that is to be in front last.
    pub viewed: HashMap<WindowId, Vec<PageId>>,
    /// What is still to come of the commands that were sent.
    pub replies: HashMap<u64, Reply>,
    /// Pages that are about to be opened, by their first address, and who asked for them.
    expected: HashMap<String, (SessionId, Control)>,
    last_expected: usize,
    /// How many more pages the browser has to stay for.
    pub places: usize,
    /// The browser ends, or was told to.
    pub leaving: bool,
    /// Nothing more will be heard from the browser.
    pub gone: bool,
    /// Which page a link belongs to: its own, or that of a frame that another process draws.
    links: HashMap<String, PageId>,
}

pub enum Reply {
    Awaited,
    Arrived(Result<Value, String>),
    /// Will say where a page has been, where it is and where it can go back and forward to.
    History(PageId),
}

/// What an event leaves to do, now that it has been taken in.
pub enum Task {
    /// Prepare a new page and let it run.
    Welcome(PageId, Link),
    /// Prepare a frame that another process draws, and let it run.
    WelcomeFrame(Link),
    /// Close a page that belongs to nobody.
    TurnAway { target: String },
    /// Say whether the page may go to this address.
    Guard {
        page: PageId,
        link: Link,
        request: String,
        address: String,
    },
    /// A frame inside a page may go where the browser lets it.
    LetPass { link: Link, request: String },
    /// Tell a server that nobody gives it a password.
    Decline { link: Link, request: String },
    /// Look up the page's title and history, which are different now.
    LookUp(PageId, Link),
    /// A page has begun to download a file.
    Download {
        owner: SessionId,
        guid: String,
        address: String,
        name: String,
    },
    DownloadProgress {
        guid: String,
        received: u64,
        progress: Progress,
    },
    /// The page wanted to go to an address that another program would have to open.
    LedOut(PageId, String),
    /// The user has asked for a menu on the page.
    OpenMenu(PageId, Menu),
    /// The dialog is gone that lay over the page, which may have been drawn before that was known.
    Uncovered(PageId),
    /// Something else about the page is different.
    Tell(PageId),
    /// A page of this session has gone.
    Closed(SessionId),
}

impl State {
    pub fn page(&mut self, link: &Link) -> Option<&mut Tracked> {
        self.pages.get_mut(self.links.get(link.as_ref()?)?)
    }

    /// Announces a page that is about to be opened for a session. It has to be opened with the
    /// returned address, by which it is known from its first moment.
    pub fn expect(&mut self, session: SessionId, control: Control) -> String {
        self.last_expected += 1;
        let address = format!("{BLANK}#{}", self.last_expected);
        self.expected.insert(address.clone(), (session, control));
        address
    }

    /// A page of this session.
    pub fn find(&mut self, session: SessionId, page: PageId) -> Result<&mut Tracked, Refusal> {
        let found = self.pages.get_mut(&page);
        let found = found.filter(|page| page.owner == session);
        found.ok_or(Refusal::NoSuchPage(page))
    }

    /// The pages of a session.
    pub fn of(&self, session: SessionId) -> impl Iterator<Item = &Tracked> {
        self.pages
            .values()
            .filter(move |page| page.owner == session)
    }

    pub fn reply(&mut self, id: u64, result: Result<Value, String>) -> Option<Task> {
        match self.replies.get_mut(&id) {
            Some(Reply::History(page)) => {
                let page = *page;
                self.replies.remove(&id);
                let page = self.pages.get_mut(&page)?;
                page.lookups -= 1;
                if let Ok(history) = result {
                    page.set_history(&history);
                }
                return Some(Task::Tell(page.page.id));
            }
            Some(reply) => *reply = Reply::Arrived(result),
            None => {}
        }
        None
    }

    /// Takes in one event. `next_id` is asked for if it is about a new page.
    pub fn hear(
        &mut self,
        link: &Link,
        event: Event,
        next_id: impl FnOnce() -> PageId,
    ) -> Option<Task> {
        match event {
            Event::Attached {
                session_id,
                target_info,
            } => match target_info.r#type.as_str() {
                "page" => {
                    let expected = self.expected.remove(&target_info.url);
                    let expected = expected.map(|(owner, control)| (None, owner, control));
                    let opener = self.opener(&target_info).map(|page| {
                        let id = page.page.id;
                        (Some(id), page.owner, page.page.control.clone())
                    });
                    let Some((opener, owner, control)) = expected.or(opener) else {
                        let target = target_info.target_id;
                        return Some(Task::TurnAway { target });
                    };
                    let id = next_id();
                    let link = Some(session_id.clone());
                    self.links.insert(session_id, id);
                    let page = Page {
                        id,
                        opener,
                        address: BLANK.to_owned(),
                        title: String::new(),
                        loading: false,
                        can_go_back: false,
                        can_go_forward: false,
                        control,
                        dialog: None,
                        wants_files: None,
                        crashed: false,
                    };
                    let behind = opener.is_some() && target_info.opener_id.is_none();
                    let mut page = Tracked::new(page, owner, target_info, link.clone());
                    page.behind = behind;
                    self.pages.insert(id, page);
                    Some(Task::Welcome(id, link))
                }
                "iframe" => {
                    let page = *self.links.get(link.as_ref()?)?;
                    self.links.insert(session_id.clone(), page);
                    Some(Task::WelcomeFrame(Some(session_id)))
                }
                _ => None,
            },
            Event::Detached { session_id } => {
                let id = self.links.remove(&session_id)?;
                let own = self.pages.get(&id)?.link.as_ref() == Some(&session_id);
                if !own {
                    return None;
                }
                self.links.retain(|_, page| *page != id);
                self.fronts.retain(|_, page| *page != id);
                self.pages.remove(&id).map(|page| Task::Closed(page.owner))
            }
            Event::Crashed { target_id } => {
                let page = self.by_target(&target_id)?;
                page.page.crashed = true;
                page.page.loading = false;
                page.page.dialog = None;
                Some(Task::Tell(page.page.id))
            }
            Event::DownloadBegan {
                frame_id,
                guid,
                url,
                suggested_filename,
            } => {
                let mut pages = self.pages.values();
                let page = pages.find(|page| page.frames.contains_key(&frame_id))?;
                Some(Task::Download {
                    owner: page.owner,
                    guid,
                    address: url,
                    name: suggested_filename,
                })
            }
            Event::DownloadProgress {
                guid,
                received_bytes,
                state,
            } => Some(Task::DownloadProgress {
                guid,
                received: received_bytes as u64,
                progress: state,
            }),
            event => self.page(link)?.hear(link, event),
        }
    }

    /// The page that has opened this one.
    fn opener(&mut self, opened: &Target) -> Option<&mut Tracked> {
        if let Some(opener) = &opened.opener_id {
            let page = self.by_target(opener)?;
            page.opening = page.opening.saturating_sub(1);
            page.wants_behind = false;
            return Some(page);
        }
        // The browser does not say who has opened a page that stays behind.
        let mut pages = self.pages.values_mut();
        let page =
            pages.find(|page| page.wants_behind && page.context == opened.browser_context_id)?;
        page.wants_behind = false;
        Some(page)
    }

    fn by_target(&mut self, target: &str) -> Option<&mut Tracked> {
        self.pages.values_mut().find(|page| page.target == target)
    }
}
