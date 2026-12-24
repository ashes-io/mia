use std::{path::PathBuf, time::Duration};

use mia_domain::SessionId;
use serde_json::json;

use crate::{PageId, Refusal, browser::Core};

/// Something an agent does with its pages. Elements are named by the numbers in the last
/// `Snapshot` of their page.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// List the pages of the session.
    Pages,
    /// Open an address in a new page, or in the given one.
    Open {
        address: String,
        page: Option<PageId>,
    },
    Close {
        page: PageId,
    },
    /// Describe what is on a page, or `within` one of its elements, in about as many characters
    /// as `limit` allows.
    Snapshot {
        page: PageId,
        within: Option<u32>,
        limit: Option<usize>,
    },
    Click {
        page: PageId,
        element: u32,
    },
    /// Put text in the place of what a field holds.
    Fill {
        page: PageId,
        element: u32,
        text: String,
    },
    /// Press a key such as `Enter` or `Control+a`.
    Press {
        page: PageId,
        key: String,
    },
    /// Select the options with these labels or values in a selection list.
    Select {
        page: PageId,
        element: u32,
        options: Vec<String>,
    },
    /// Scroll down by this many pixels whatever holds the element, or else the page.
    Scroll {
        page: PageId,
        element: Option<u32>,
        down: f64,
    },
    Wait {
        page: PageId,
        until: Until,
        limit: Duration,
    },
    /// Take a picture of what is visible of a page, or of one element.
    Screenshot {
        page: PageId,
        element: Option<u32>,
    },
    /// Read what the page wrote to its console and what went wrong in it.
    Logs {
        page: PageId,
    },
    /// Run a script in the page and return its value.
    Evaluate {
        page: PageId,
        script: String,
    },
    /// Give files to a file field, or else to the one that the page last opened a chooser for.
    Upload {
        page: PageId,
        element: Option<u32>,
        files: Vec<PathBuf>,
    },
    /// List the files that the session's pages have downloaded.
    Downloads,
    /// Answer the dialog that a page shows.
    Dialog {
        page: PageId,
        accept: bool,
        text: Option<String>,
    },
    /// Give a page to the user, who is told the reason.
    HandOver {
        page: PageId,
        reason: String,
    },
}

/// What an agent waits for on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Until {
    /// The page has finished loading.
    Loaded,
    /// The page is at this address.
    Address(String),
    /// An element matches this CSS selector.
    Present(String),
    /// No element matches this CSS selector.
    Absent(String),
    /// This JavaScript expression is true.
    Script(String),
}

/// What an action tells the agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A JSON object. What comes from a page is in fields whose names say `untrusted`.
    Text(String),
    /// A picture in the PNG format.
    Picture(Vec<u8>),
}

impl Core {
    /// Carries out an action, and takes as long as it does.
    pub fn act(&self, session: SessionId, action: Action) -> Result<Answer, Refusal> {
        let look = |page| self.visit(session, page, false);
        let act = |page| self.visit(session, page, true);
        let answer = match action {
            Action::Pages => self.pages_of(session),
            Action::Open { address, page } => self.open_for_agent(session, &address, page)?,
            Action::Close { page } => self.close_for_agent(session, page)?,
            Action::Snapshot {
                page,
                within,
                limit,
            } => look(page)?.snapshot(within, limit)?,
            Action::Click { page, element } => act(page)?.click(element)?,
            Action::Fill {
                page,
                element,
                text,
            } => act(page)?.fill(element, &text)?,
            Action::Press { page, key } => act(page)?.press(&key)?,
            Action::Select {
                page,
                element,
                options,
            } => act(page)?.select(element, &options)?,
            Action::Scroll {
                page,
                element,
                down,
            } => act(page)?.scroll(element, down)?,
            Action::Wait { page, until, limit } => look(page)?.wait(until, limit)?,
            Action::Screenshot { page, element } => {
                let picture = look(page)?.screenshot(element)?;
                return Ok(Answer::Picture(picture));
            }
            Action::Logs { page } => look(page)?.logs()?,
            Action::Evaluate { page, script } => act(page)?.evaluate(&script)?,
            Action::Upload {
                page,
                element,
                files,
            } => act(page)?.upload(element, files)?,
            Action::Downloads => {
                json!({ "downloads": self.house.downloads.describe(session) })
            }
            Action::Dialog { page, accept, text } => {
                self.answer_dialog(session, page, accept, text)?
            }
            Action::HandOver { page, reason } => self.hand_over(session, page, reason)?,
        };
        Ok(Answer::Text(answer.to_string()))
    }
}
