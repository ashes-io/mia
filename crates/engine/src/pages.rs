//! What agents do with their pages in the browser, and what they need the user for there.

use std::{io, path::Path, thread};

use mia_bridge::{PageCall, PageNumber, Responder, ToolResult};
use mia_browser::{Action, Answer, Browser, Control, Event, Refusal, Rules};
use mia_domain::{BotId, PageId, Permit, Refused, Session, SessionId, Wish};

use crate::core::{Core, Inbox};

/// Tells the engine about pages from now on.
pub fn follow(browser: &Browser, inbox: Inbox) -> io::Result<()> {
    let events = browser.subscribe();
    let tell = move || {
        while let Some(event) = events.next_blocking() {
            if let Event::Pages(session) = event {
                inbox.put(move |core| core.look_at_pages(session));
            }
        }
    };
    let thread = thread::Builder::new().name("page events".into());
    thread.spawn(tell).map(drop)
}

impl Core {
    /// Does what an agent wants with its pages, and answers when that is done.
    pub fn use_browser(&mut self, id: SessionId, call: PageCall, answer: Responder<ToolResult>) {
        let rules = self.known(id).ok().and_then(|session| self.rules(session));
        let Some(rules) = rules else {
            let _ = answer.send(ToolResult::error("This session is over."));
            return;
        };
        let action = action(call, &rules.folder);
        let handed_over = match &action {
            Action::HandOver { page, reason } => Some(Wish::Page {
                page: *page,
                reason: Some(reason.clone()),
            }),
            _ => None,
        };
        let browser = self.browser.clone();
        let inbox = self.inbox.clone();
        self.after_saving(move || {
            browser.set_rules(id, rules);
            browser.act(id, action, move |outcome| {
                inbox.put(move |core| core.has_acted(id, handed_over, outcome, answer));
            });
        });
    }

    /// `handed_over` is what the agent waits for if the action was carried out.
    fn has_acted(
        &mut self,
        id: SessionId,
        handed_over: Option<Wish>,
        outcome: Result<Answer, Refusal>,
        answer: Responder<ToolResult>,
    ) {
        let wish = match &outcome {
            Ok(_) => handed_over,
            Err(Refusal::NeedsPermit(permit)) => Some(Wish::Permit(permit.clone())),
            Err(Refusal::UserHasControl(page)) => Some(Wish::Page {
                page: *page,
                reason: None,
            }),
            Err(_) => None,
        };
        let now = self.now();
        if let Some(wish) = wish
            && let Some(session) = self.ledger.edit::<Session>(id)
            && (session.has_open_job() || !session.is_worker())
        {
            session.page_requests.ask(wish, now);
            // The user may have been faster.
            self.look_at_pages(id);
        }
        let result = match outcome {
            Ok(Answer::Text(text)) => ToolResult::ok(text),
            Ok(Answer::Picture(png)) => ToolResult::picture(&png),
            Err(Refusal::NeedsPermit(permit)) => ToolResult::error(format!(
                "Nothing was done, because only the user can allow you to {permit}. mia has asked \
                 them, and tells you what they say. Go on with what does not depend on it, or end \
                 your turn."
            )),
            Err(refusal) => ToolResult::error(format!("This did not work: {refusal}.")),
        };
        self.after_saving(move || {
            let _ = answer.send(result);
        });
    }

    /// Finds out about the pages that an agent waits for whether the user still has them.
    pub fn look_at_pages(&mut self, id: SessionId) {
        let Ok(session) = self.known(id) else { return };
        let open = session.page_requests.open().iter();
        let awaited: Vec<_> = open
            .filter_map(|request| match request.wish {
                Wish::Page { page, .. } => Some(page),
                Wish::Permit(_) => None,
            })
            .collect();
        if awaited.is_empty() {
            return;
        }
        let pages = self.browser.pages(id);
        for awaited in awaited {
            let page = pages.iter().find(|page| page.id == awaited);
            if page.is_none_or(|page| page.control == Control::Agent) {
                if let Some(session) = self.ledger.edit::<Session>(id) {
                    session.page_requests.is_settled(awaited, page.is_some());
                }
                self.try_again(id);
                self.stirred = true;
            }
        }
    }

    /// The user lets the agent do something that it has asked for, or not.
    pub fn permit(&mut self, id: SessionId, permit: &Permit, allowed: bool) -> Result<(), Refused> {
        let session = self.existing(id)?;
        if !session.page_requests.decide(permit, allowed) {
            return Err(Refused::Gone);
        }
        self.try_again(id);
        Ok(())
    }

    pub fn hand_back(&mut self, id: SessionId, page: PageId) -> Result<(), Refused> {
        self.known(id)?;
        let mut pages = self.browser.pages(id).into_iter();
        pages.find(|known| known.id == page).ok_or(Refused::Gone)?;
        let browser = self.browser.clone();
        self.after_saving(move || browser.hand_back(page));
        Ok(())
    }

    /// What a session may do in the browser. Nothing if it has no folder to work in.
    fn rules(&self, session: &Session) -> Option<Rules> {
        let folder = match &session.worktree {
            Some(worktree) => worktree.folder.clone(),
            None => self.folder(session).ok()?.path().to_owned(),
        };
        let project = session
            .project
            .and_then(|project| self.ledger.workbench().project(project));
        Some(Rules {
            folder,
            permissions: session.permission,
            lasting_logins: project.is_some_and(|project| project.lasting_logins),
            permits: session.page_requests.permits().to_vec(),
        })
    }

    /// Whether the agent of a session gets the tools for the browser.
    pub fn has_browser(&self, session: &Session) -> bool {
        let bot = session.bot();
        let bot = bot.and_then(|bot| self.ledger.workbench().bot(bot));
        bot.is_none_or(|bot| bot.browser)
    }

    /// The user has given the browser to a bot and its workers, or taken it away.
    pub fn offer_browser(&mut self, bot: BotId, offered: bool) {
        for id in self.sessions_of_bot(bot) {
            let bridge = self.bridge.clone();
            self.after_saving(move || bridge.offer_browser(id, offered));
            if !offered {
                self.leave_pages(id);
            }
        }
    }

    /// Closes the pages that only the agent of a session needed, and drops what it wanted there.
    pub fn leave_pages(&mut self, id: SessionId) {
        if let Some(session) = self.ledger.edit::<Session>(id) {
            session.page_requests.withdraw();
        }
        self.close_pages(id);
    }

    /// Closes the pages that the agent of a session has control of.
    pub fn close_pages(&mut self, id: SessionId) {
        let browser = self.browser.clone();
        self.after_saving(move || {
            let pages = browser.pages(id).into_iter();
            for page in pages.filter(|page| page.control == Control::Agent) {
                browser.close(page.id);
            }
        });
    }
}

/// The agent names files as seen from its `folder`.
fn action(call: PageCall, folder: &Path) -> Action {
    use PageCall::*;
    let id = |PageNumber(page)| PageId(page);
    match call {
        BrowserTabs {} => Action::Pages,
        BrowserOpen { address, page } => Action::Open {
            address,
            page: page.map(id),
        },
        BrowserClose { page } => Action::Close { page: id(page) },
        BrowserSnapshot {
            page,
            within,
            limit,
        } => Action::Snapshot {
            page: id(page),
            within,
            limit,
        },
        BrowserClick { page, element } => Action::Click {
            page: id(page),
            element,
        },
        BrowserFill {
            page,
            element,
            text,
        } => Action::Fill {
            page: id(page),
            element,
            text,
        },
        BrowserPress { page, key } => Action::Press {
            page: id(page),
            key,
        },
        BrowserSelect {
            page,
            element,
            options,
        } => Action::Select {
            page: id(page),
            element,
            options,
        },
        BrowserScroll {
            page,
            element,
            down,
        } => Action::Scroll {
            page: id(page),
            element,
            down,
        },
        BrowserWait(wait) => Action::Wait {
            page: id(wait.page),
            until: wait.until,
            limit: wait.limit,
        },
        BrowserScreenshot { page, element } => Action::Screenshot {
            page: id(page),
            element,
        },
        BrowserLogs { page } => Action::Logs { page: id(page) },
        BrowserEvaluate { page, script } => Action::Evaluate {
            page: id(page),
            script,
        },
        BrowserUpload {
            page,
            element,
            files,
        } => Action::Upload {
            page: id(page),
            element,
            files: files.into_iter().map(|file| folder.join(file)).collect(),
        },
        BrowserDownloads {} => Action::Downloads,
        BrowserDialog { page, accept, text } => Action::Dialog {
            page: id(page),
            accept,
            text,
        },
        BrowserHandOver { page, reason } => Action::HandOver {
            page: id(page),
            reason,
        },
    }
}
