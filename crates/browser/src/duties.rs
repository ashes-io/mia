//! What mia does when the browser or its display reports something.

#[cfg(windows)]
use std::sync::Arc;
#[cfg(unix)]
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use mia_display::{Change, WindowId};
use serde::Deserialize as _;
use serde_json::{Value, json};

use crate::{
    Control, Event, PageId, Refusal,
    address::INSIDE,
    events::lock,
    protocol::{Frame, Link},
    run::{ANSWER, Run, spawn},
    state::Task,
};

impl Run {
    /// Takes in what the display reports.
    pub fn take_in(&self, change: Change) {
        match change {
            Change::WantsLess(window) => self.change(|state| state.asking = Some(window)),
            Change::Drawn(window) => {
                if let Some((page, _)) = self.in_front(window) {
                    self.house.followers.tell(Event::Drawn(page));
                }
            }
            Change::Titled(window) => {
                if let Some((page, link)) = self.in_front(window) {
                    self.look_up(page, &link);
                }
            }
            Change::Copied(text) => self.house.followers.tell(Event::Copied(text)),
        }
    }

    fn in_front(&self, window: WindowId) -> Option<(PageId, Link)> {
        let state = self.state();
        let page = state.pages.get(state.fronts.get(&window)?)?;
        Some((page.page.id, page.link.clone()))
    }

    /// Does what an event asks for, without keeping the next one waiting.
    pub fn carry_out(self: &Arc<Self>, task: Task) {
        let run = self.clone();
        match task {
            Task::Uncovered(page) => {
                self.house.followers.tell(Event::Drawn(page));
                self.carry_out(Task::Tell(page));
            }
            Task::Tell(page) => {
                let owner = self.state().pages.get(&page).map(|page| page.owner);
                if let Some(owner) = owner {
                    self.house.followers.tell(Event::Pages(owner));
                }
            }
            Task::LedOut(page, address) => {
                self.house.followers.tell(Event::LedOut(page, address));
            }
            Task::OpenMenu(page, menu) => self.house.followers.tell(Event::Menu(page, menu)),
            Task::Closed(owner) => self.house.followers.tell(Event::Pages(owner)),
            Task::LookUp(page, link) => {
                self.look_up(page, &link);
                self.carry_out(Task::Tell(page));
            }
            Task::LetPass { link, request } => {
                let params = json!({ "requestId": request });
                self.post(&link, "Fetch.continueRequest", params);
            }
            Task::Decline { link, request } => {
                // The browser would ask in a window of its own, where nobody sees it.
                let params = json!({
                    "requestId": request,
                    "authChallengeResponse": { "response": "CancelAuth" },
                });
                self.post(&link, "Fetch.continueWithAuth", params);
            }
            Task::TurnAway { target } => {
                self.post(&None, "Target.closeTarget", json!({ "targetId": target }));
            }
            Task::Welcome(page, link) => {
                spawn("new page", move || {
                    // Fails only if the page or the browser has gone meanwhile.
                    let _ = run.welcome(page, &link);
                });
            }
            Task::WelcomeFrame(link) => {
                spawn("new frame", move || {
                    let _ = run.prepare(&link, Vec::new());
                });
            }
            Task::Guard {
                page,
                link,
                request,
                address,
            } => {
                spawn("guard", move || run.guard(page, &link, &request, &address));
            }
            Task::Download {
                owner,
                guid,
                address,
                name,
            } => self.house.downloads.began(owner, guid, address, name),
            Task::DownloadProgress {
                guid,
                received,
                progress,
            } => {
                let complete = self.house.downloads.progress(&guid, received, progress);
                if let Some((owner, file)) = complete {
                    self.house.followers.tell(Event::Downloaded(owner, file));
                }
            }
        }
    }

    /// Prepares a new page and lets it run.
    fn welcome(&self, page: PageId, link: &Link) -> Result<(), Refusal> {
        let documents = json!([{ "urlPattern": "*", "resourceType": "Document" }]);
        let on = json!({ "enabled": true });
        self.prepare(
            link,
            vec![
                ("Page.setInterceptFileChooserDialog", on.clone()),
                ("Emulation.setFocusEmulationEnabled", on),
                (
                    "Fetch.enable",
                    json!({ "patterns": documents, "handleAuthRequests": true }),
                ),
            ],
        )?;
        let window = self.find_window(link)?;
        let (owner, to_be_seen) = self.change(|state| {
            state.fronts.insert(window, page);
            let page = state
                .pages
                .get_mut(&page)
                .ok_or(Refusal::NoSuchPage(page))?;
            page.window = Some(window);
            let by_user = page.page.opener.is_none() && page.page.control != Control::Agent;
            Ok((page.owner, !by_user && !page.behind))
        })?;
        // A page that another opens is in front of it at first.
        self.show_viewed(window);
        if to_be_seen {
            self.house.followers.tell(Event::Opened(owner, page));
        }
        self.house.followers.tell(Event::Pages(owner));
        Ok(())
    }

    /// The window that shows a page. The browser has numbers of its own for windows. To learn
    /// which one it means, mia tells it to make the window smaller, and sees which one asks the
    /// display for that.
    #[cfg(unix)]
    fn find_window(&self, link: &Link) -> Result<WindowId, Refusal> {
        let mut windows = lock(&self.windows);
        let started = Instant::now();
        let number = loop {
            let answer = self.call(link, "Browser.getWindowForTarget", json!({}))?;
            let number = answer["windowId"].as_i64().unwrap_or_default();
            if let Some(window) = windows.get(&number) {
                return Ok(*window);
            }
            // A new window does not know at once that it fills the screen, and would not ask.
            if answer["bounds"]["windowState"] == "fullscreen" {
                break number;
            }
            if started.elapsed() > ANSWER {
                return Err(Refusal::Unresponsive);
            }
            thread::sleep(Duration::from_millis(20));
        };
        let resize = |state: &str| {
            let params = json!({ "windowId": number, "bounds": { "windowState": state } });
            self.call(&None, "Browser.setWindowBounds", params)
        };
        self.change(|state| state.asking = None);
        resize("normal")?;
        let window = self.until(ANSWER, |state| state.asking.take())?;
        resize("fullscreen")?;
        windows.insert(number, window);
        Ok(window)
    }

    #[cfg(windows)]
    fn find_window(&self, link: &Link) -> Result<WindowId, Refusal> {
        let mut windows = lock(&self.windows);
        if let Ok(answer) = self.call(link, "Browser.getWindowForTarget", json!({}))
            && let Some(number) = answer["windowId"].as_i64()
        {
            return Ok(*windows
                .entry(number)
                .or_insert_with(|| self.display.add_window()));
        }
        let _ = ANSWER;
        Ok(self.display.add_window())
    }

    /// Turns on the reports of a page or frame, does more to it, and lets it run.
    fn prepare(&self, link: &Link, more: Vec<(&str, Value)>) -> Result<(), Refusal> {
        const BESIDE: &str = include_str!("scripts/beside.js");
        let beside = json!({
            "source": format!("({BESIDE})({})", json!(INSIDE)),
            "worldName": "mia",
            "runImmediately": true,
        });
        let told = json!({ "name": "toldByPage", "executionContextName": "mia" });
        let mut commands = vec![
            ("Page.enable", json!({})),
            ("Runtime.enable", json!({})),
            ("Network.enable", json!({})),
            ("DOM.enable", json!({})),
            ("Target.setAutoAttach", auto_attach()),
            ("Runtime.addBinding", told),
            ("Page.addScriptToEvaluateOnNewDocument", beside),
        ];
        commands.extend(more);
        commands.push(("Runtime.runIfWaitingForDebugger", json!({})));
        // Some pages answer only once they run. The order is kept nevertheless.
        let sent = commands
            .into_iter()
            .map(|(method, params)| self.send(link, method, params));
        self.answers(sent.collect())?;
        // A document that is older than the reports is not among them.
        let mut tree = self.call(link, "Page.getFrameTree", json!({}))?;
        if let Ok(frame) = Frame::deserialize(tree["frameTree"]["frame"].take()) {
            self.change(|state| {
                if let Some(page) = state.page(link) {
                    page.set_document(link, &frame);
                }
            });
        }
        Ok(())
    }

    /// Decides whether a page may go to an address.
    fn guard(&self, page: PageId, link: &Link, request: &str, address: &str) {
        let asked = {
            let state = self.state();
            let page = state.pages.get(&page);
            // Where the user goes is up to them.
            let by_agent = page.filter(|page| page.page.control == Control::Agent);
            by_agent.map(|page| page.owner)
        };
        let refused = asked.and_then(|owner| self.house.sessions.check_host(owner, address).err());
        if let Some(Refusal::NeedsPermit(permit)) = refused {
            self.change(|state| {
                if let Some(page) = state.pages.get_mut(&page) {
                    page.kept_from = Some(Refusal::NeedsPermit(permit));
                }
            });
            // This leaves the page where it is.
            let params = json!({ "requestId": request, "errorReason": "Aborted" });
            self.post(link, "Fetch.failRequest", params);
        } else {
            let params = json!({ "requestId": request });
            self.post(link, "Fetch.continueRequest", params);
        }
    }
}

/// Attaches to all pages and frames, and stops new ones before anything in them runs.
pub fn auto_attach() -> Value {
    json!({
        "autoAttach": true,
        "waitForDebuggerOnStart": true,
        "flatten": true,
        "filter": [{ "type": "page" }, { "type": "iframe" }],
    })
}
