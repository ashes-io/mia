//! Opening pages, showing them and closing them.

use std::{sync::Arc, time::Duration};

use mia_display::WindowId;
use mia_domain::SessionId;
use serde_json::{Value, json};

use crate::{
    Control, PageId, Refusal,
    events::lock,
    protocol::Link,
    run::{ANSWER, Run},
    session::Profile,
    state::Reply,
};

/// A page is in front of the others in its window.
pub struct Shown {
    run: Arc<Run>,
    window: WindowId,
}

impl Run {
    /// Opens an empty page.
    pub fn new_page(&self, session: SessionId, control: Control) -> Result<PageId, Refusal> {
        let context = self.context(self.house.sessions.profile(session))?;
        let address = self.change(|state| state.expect(session, control));
        let mut params = json!({ "url": address, "newWindow": true });
        if let Some(context) = context {
            params["browserContextId"] = context.into();
        }
        let created = self.call(&None, "Target.createTarget", params)?;
        let target = created["targetId"].as_str().unwrap_or_default().to_owned();
        self.until(ANSWER, |state| {
            let mut pages = state.pages.values();
            let page = pages.find(|page| page.target == target && page.window.is_some())?;
            Some(page.page.id)
        })
    }

    /// What the browser calls a profile. It has no name for the lasting one.
    fn context(&self, profile: Profile) -> Result<Option<String>, Refusal> {
        let mut contexts = lock(&self.contexts);
        if let Some(context) = contexts.get(&profile) {
            return Ok(context.clone());
        }
        let context = match profile {
            Profile::Lasting => None,
            Profile::Of(_) => {
                let created = self.call(&None, "Target.createBrowserContext", json!({}))?;
                created["browserContextId"].as_str().map(str::to_owned)
            }
        };
        self.furnish(profile, context.as_deref())?;
        contexts.insert(profile, context.clone());
        Ok(context)
    }

    /// Prepares a profile: what no page may do, where downloads go, and the cookies it had.
    fn furnish(&self, profile: Profile, context: Option<&str>) -> Result<(), Refusal> {
        const REFUSED: [&str; 8] = [
            "camera",
            "microphone",
            "geolocation",
            "notifications",
            "clipboard-read",
            "local-network-access",
            "local-network",
            "loopback-network",
        ];
        for name in REFUSED {
            // Not every browser knows all of them. What it has not refused it would ask about in
            // a window that nobody sees, which leaves the page without it as well.
            let params = json!({ "permission": { "name": name }, "setting": "denied" });
            self.post(&None, "Browser.setPermission", within(context, params));
        }
        let downloads = json!({
            "behavior": "allowAndName",
            "downloadPath": self.house.downloads.incoming(),
            "eventsEnabled": true,
        });
        self.call(
            &None,
            "Browser.setDownloadBehavior",
            within(context, downloads),
        )?;
        if let Some(cookies) = self.house.sessions.take_cookies(profile) {
            let params = json!({ "cookies": cookies });
            self.call(&None, "Storage.setCookies", within(context, params))?;
        }
        Ok(())
    }

    /// Puts the cookies of all sessions aside before the program ends. The lasting profile sees to
    /// its own.
    pub fn keep_cookies(&self) {
        for (profile, context) in lock(&self.contexts).drain() {
            let Some(context) = context else { continue };
            let params = within(Some(&context), json!({}));
            if let Ok(mut answer) = self.call(&None, "Storage.getCookies", params) {
                let cookies = answer["cookies"].take();
                self.house.sessions.keep_cookies(profile, cookies);
            }
        }
    }

    /// Leaves a page for another address. What becomes of it can be seen on the page.
    pub fn go_to(&self, page: PageId, address: &str) {
        if let Some(link) = self.link(page) {
            self.end_scripts(page);
            self.post(&link, "Page.navigate", json!({ "url": address }));
        }
    }

    /// Ends a script that keeps the page from doing anything else.
    pub fn end_scripts(&self, page: PageId) {
        let Some(link) = self.link(page) else { return };
        let sign = self.send(&link, "Runtime.evaluate", json!({ "expression": "1" }));
        if self.answer(sign, Duration::from_secs(1), |_| None) == Err(Refusal::Unresponsive) {
            self.post(&link, "Runtime.terminateExecution", json!({}));
        }
    }

    /// Asks for the title and the history of a page.
    pub fn look_up(&self, page: PageId, link: &Link) {
        self.change(|state| {
            if let Some(page) = state.pages.get_mut(&page) {
                page.lookups += 1;
            }
        });
        let method = "Page.getNavigationHistory";
        self.send_for(Reply::History(page), link, method, json!({}));
    }

    /// Shows a page in its window, where another may be in front of it, for as long as the result
    /// lives. After that the window shows again what the user views.
    pub fn show(self: &Arc<Self>, page: PageId, window: WindowId) -> Shown {
        self.bring_to_front(page, window);
        Shown {
            run: self.clone(),
            window,
        }
    }

    pub fn bring_to_front(&self, page: PageId, window: WindowId) {
        let behind = self.change(|state| {
            let before = state.fronts.insert(window, page);
            let page = state.pages.get(&page).filter(|_| before != Some(page));
            page.map(|page| page.target.clone())
        });
        if let Some(target) = behind {
            let params = json!({ "targetId": target });
            self.post(&None, "Target.activateTarget", params);
        }
    }

    /// Shows the page that the user views, if they view one in this window.
    pub fn show_viewed(&self, window: WindowId) {
        let viewed = self
            .state()
            .viewed
            .get(&window)
            .and_then(|it| it.last().copied());
        if let Some(page) = viewed {
            self.bring_to_front(page, window);
        }
    }

    /// `None` if the page has gone.
    fn link(&self, page: PageId) -> Option<Link> {
        self.state().pages.get(&page).map(|page| page.link.clone())
    }

    /// Closes a page without asking it.
    pub fn close(&self, page: PageId) -> Result<(), Refusal> {
        let target = self
            .state()
            .pages
            .get(&page)
            .map(|page| page.target.clone());
        let Some(target) = target else { return Ok(()) };
        self.call(&None, "Target.closeTarget", json!({ "targetId": target }))?;
        self.until(ANSWER, |state| {
            (!state.pages.contains_key(&page)).then_some(())
        })
    }

    /// Closes the pages of a session and forgets its cookies and storage.
    pub fn end_session(&self, session: SessionId) {
        let pages = self
            .state()
            .of(session)
            .map(|page| page.page.id)
            .collect::<Vec<_>>();
        for page in pages {
            // It is gone with the browser at the latest.
            let _ = self.close(page);
        }
        if let Some(context) = lock(&self.contexts).remove(&Profile::Of(session)) {
            let params = within(context.as_deref(), json!({}));
            self.post(&None, "Target.disposeBrowserContext", params);
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.run.show_viewed(self.window);
    }
}

/// Limits a command to a profile.
fn within(context: Option<&str>, mut params: Value) -> Value {
    if let Some(context) = context {
        params["browserContextId"] = context.into();
    }
    params
}
