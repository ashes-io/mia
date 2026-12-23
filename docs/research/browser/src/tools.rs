//! What an agent can do with the browser. Every call names its page, and elements by reference.

use std::{path::PathBuf, time::Duration};

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    browser::{Browser, Control, Element, Page, PageId, State},
    cdp::CdpError,
};

const ANSWER: Duration = Duration::from_secs(5);
const LOAD: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tool {
    Tabs,
    Open {
        url: String,
        page: Option<PageId>,
    },
    Close {
        page: PageId,
    },
    Snapshot {
        page: PageId,
    },
    Click {
        page: PageId,
        r#ref: u32,
    },
    Fill {
        page: PageId,
        r#ref: u32,
        text: String,
    },
    Press {
        page: PageId,
        key: String,
    },
    Select {
        page: PageId,
        r#ref: u32,
        values: Vec<String>,
    },
    Scroll {
        page: PageId,
        r#ref: Option<u32>,
        down: f64,
    },
    Wait {
        page: PageId,
        until: Until,
        timeout_ms: u64,
    },
    Screenshot {
        page: PageId,
        r#ref: Option<u32>,
    },
    Logs {
        page: PageId,
    },
    Evaluate {
        page: PageId,
        script: String,
    },
    Upload {
        page: PageId,
        r#ref: u32,
        files: Vec<PathBuf>,
    },
    Downloads,
    Dialog {
        page: PageId,
        accept: bool,
        text: Option<String>,
    },
}

/// Conditions a page states itself: its own load, address, elements, attributes or script values.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Until {
    Loaded,
    Url(String),
    /// A CSS selector that matches an element, or no longer matches one.
    Present(String),
    Absent(String),
    /// A script expression that becomes truthy.
    Script(String),
    /// The user has handed the page back.
    HandedBack,
}

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("there is no page {0} in this browser context")]
    NoSuchPage(PageId),
    #[error(
        "element {0} is gone: its document was replaced or it was removed; take a new snapshot"
    )]
    StaleRef(u32),
    #[error("the user has taken control of this page")]
    UserInControl,
    #[error("a {} dialog is open: {}", .0.kind, .0.message)]
    DialogOpen(crate::browser::Dialog),
    #[error("element {reference} is covered by {by}")]
    Covered { reference: u32, by: String },
    #[error("element {reference} cannot take this action: {reason}")]
    NotUsable { reference: u32, reason: String },
    #[error("could not open {url}: {reason}")]
    Navigation { url: String, reason: String },
    #[error("the page crashed; open an address to restart it")]
    PageCrashed,
    #[error("the page does not respond: {0}")]
    Unresponsive(CdpError),
    #[error("the condition did not come true in time")]
    WaitTimeout,
    #[error("the script threw: {0}")]
    Script(String),
    #[error("unknown key {0}")]
    UnknownKey(String),
    #[error(transparent)]
    Protocol(CdpError),
}

impl From<CdpError> for ToolError {
    fn from(error: CdpError) -> Self {
        match error {
            CdpError::Timeout { .. } => Self::Unresponsive(error),
            other => Self::Protocol(other),
        }
    }
}

type Outcome<T = Value> = Result<T, ToolError>;

/// One agent session's view: only the pages of its own context exist for it.
pub struct Agent<'a> {
    pub browser: &'a Browser,
    pub context: String,
}

impl Agent<'_> {
    pub async fn call(&self, tool: Tool) -> Outcome {
        match tool {
            Tool::Tabs => Ok(json!(
                self.browser
                    .state()
                    .pages
                    .values()
                    .filter(|page| page.context == self.context)
                    .map(brief)
                    .collect::<Vec<_>>()
            )),
            Tool::Open { url, page } => self.open(url, page).await,
            Tool::Close { page } => {
                let target = self.look(page, |page| page.target.clone())?;
                self.browser
                    .cdp
                    .call(
                        "",
                        "Target.closeTarget",
                        json!({ "targetId": target }),
                        ANSWER,
                    )
                    .await?;
                self.browser
                    .until(ANSWER, |state| {
                        (!state.pages.contains_key(&page)).then_some(())
                    })
                    .await;
                Ok(json!({ "closed": page }))
            }
            Tool::Snapshot { page } => self.snapshot(page).await,
            Tool::Click { page, r#ref } => self.act(page, self.click(page, r#ref)).await,
            Tool::Fill { page, r#ref, text } => self.act(page, self.fill(page, r#ref, text)).await,
            Tool::Press { page, key } => self.act(page, self.press(page, key)).await,
            Tool::Select {
                page,
                r#ref,
                values,
            } => self.act(page, self.select(page, r#ref, values)).await,
            Tool::Scroll { page, r#ref, down } => {
                self.act(page, self.scroll(page, r#ref, down)).await
            }
            Tool::Wait {
                page,
                until,
                timeout_ms,
            } => {
                self.wait(page, until, Duration::from_millis(timeout_ms))
                    .await
            }
            Tool::Screenshot { page, r#ref } => self.screenshot(page, r#ref).await,
            Tool::Logs { page } => self.look(page, |page| json!(page.logs)),
            Tool::Evaluate { page, script } => self.act(page, self.evaluate(page, script)).await,
            Tool::Upload { page, r#ref, files } => {
                self.act(page, self.upload(page, r#ref, files)).await
            }
            Tool::Downloads => {
                let folder = self.browser.downloads(&self.context);
                let state = self.browser.state();
                let own = |frame: &String| {
                    state
                        .pages
                        .values()
                        .any(|page| page.context == self.context && page.frames.contains_key(frame))
                };
                Ok(json!(state.downloads.iter().filter(|download| own(&download.frame)).map(|download| {
                    json!({ "name": download.name, "url": download.url, "state": download.state, "bytes": download.received, "path": folder.join(&download.id) })
                }).collect::<Vec<_>>()))
            }
            Tool::Dialog { page, accept, text } => {
                self.in_control(page)?;
                let Some(dialog) = self.look(page, |page| page.dialog.clone())? else {
                    return Ok(json!({ "dialog": null }));
                };
                let mut params = json!({ "accept": accept });
                if let Some(text) = text {
                    params["promptText"] = text.into();
                }
                self.browser
                    .cdp
                    .call(
                        &dialog.session,
                        "Page.handleJavaScriptDialog",
                        params,
                        ANSWER,
                    )
                    .await?;
                self.browser
                    .until(ANSWER, |state| {
                        state.pages.get(&page)?.dialog.is_none().then_some(())
                    })
                    .await;
                Ok(json!({ "answered": dialog }))
            }
        }
    }

    fn look<T>(&self, page: PageId, read: impl FnOnce(&Page) -> T) -> Outcome<T> {
        if !self.browser.cdp.is_open() {
            return Err(CdpError::Gone.into());
        }
        let state = self.browser.state();
        let found = state
            .pages
            .get(&page)
            .filter(|page| page.context == self.context);
        found.map(read).ok_or(ToolError::NoSuchPage(page))
    }

    fn in_control(&self, page: PageId) -> Outcome<()> {
        match self.look(page, |page| (page.control, page.crashed))? {
            (Control::User, _) => Err(ToolError::UserInControl),
            (_, true) => Err(ToolError::PageCrashed),
            _ => Ok(()),
        }
    }

    /// Runs one action. A dialog, a takeover or a crash ends it at once instead of at the timeout.
    async fn act(&self, page: PageId, action: impl Future<Output = Outcome>) -> Outcome {
        self.in_control(page)?;
        let interrupted = |state: &State| {
            let page = state.pages.get(&page)?;
            if let Some(dialog) = &page.dialog {
                Some(ToolError::DialogOpen(dialog.clone()))
            } else if page.control == Control::User {
                Some(ToolError::UserInControl)
            } else {
                page.crashed.then_some(ToolError::PageCrashed)
            }
        };
        if let Some(error) = interrupted(&self.browser.state()) {
            return Err(error);
        }
        let known: Vec<PageId> = self.browser.state().pages.keys().copied().collect();
        let mut outcome = tokio::select! {
            biased;
            Some(error) = self.browser.until(Duration::MAX, interrupted) => return Err(error),
            outcome = action => outcome?,
        };
        // Two frames let the page's own handlers run and start a navigation, if there is one.
        let settle = self.script(
            page,
            "new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))",
        );
        let _ = tokio::time::timeout(Duration::from_millis(500), settle).await;
        if let Some(error) = interrupted(&self.browser.state()) {
            return Err(error);
        }
        self.browser
            .until(LOAD, |state| {
                state
                    .pages
                    .get(&page)
                    .is_none_or(|page| !page.loading)
                    .then_some(())
            })
            .await;
        let state = self.browser.state();
        outcome["page"] = state.pages.get(&page).map(brief).unwrap_or_default();
        let opened: Vec<Value> = state
            .pages
            .values()
            .filter(|page| page.context == self.context && !known.contains(&page.id))
            .map(brief)
            .collect();
        if !opened.is_empty() {
            outcome["opened"] = opened.into();
        }
        Ok(outcome)
    }

    async fn on(&self, session: &str, method: &str, params: Value) -> Result<Value, CdpError> {
        self.browser.cdp.call(session, method, params, ANSWER).await
    }

    async fn open(&self, url: String, page: Option<PageId>) -> Outcome {
        // Other schemes reach local files, browser settings or programs outside the browser.
        if !["http://", "https://"]
            .iter()
            .any(|scheme| url.starts_with(scheme))
        {
            return Err(ToolError::Navigation {
                url,
                reason: "only http and https addresses can be opened".into(),
            });
        }
        let page = match page {
            Some(page) => page,
            None => self.browser.new_page(&self.context, "about:blank").await?,
        };
        if self.look(page, |page| page.control)? == Control::User {
            return Err(ToolError::UserInControl);
        }
        let (session, target) =
            self.look(page, |page| (page.session.clone(), page.target.clone()))?;
        if let Some(page) = self.browser.state().pages.get_mut(&page) {
            page.crashed = false;
        }
        let answer = self
            .browser
            .cdp
            .call(&session, "Page.navigate", json!({ "url": url }), LOAD)
            .await?;
        if let Some(reason) = answer["errorText"].as_str() {
            return Err(ToolError::Navigation {
                url,
                reason: reason.to_owned(),
            });
        }
        if let Some(loader) = answer["loaderId"].as_str() {
            let loaded = self
                .browser
                .until(LOAD, |state| {
                    let page = state.pages.get(&page)?;
                    let arrived = page
                        .frames
                        .get(&target)
                        .is_some_and(|frame| frame.loader == loader);
                    (page.crashed || page.dialog.is_some() || arrived && !page.loading)
                        .then_some(page.crashed)
                })
                .await;
            if loaded.ok_or(ToolError::WaitTimeout)? {
                return Err(ToolError::PageCrashed);
            }
        }
        self.look(page, |page| json!({ "page": brief(page) }))
    }

    fn element(&self, page: PageId, reference: u32) -> Outcome<Element> {
        self.look(page, |page| page.element(reference))?
            .ok_or(ToolError::StaleRef(reference))
    }

    /// Calls a function with the element as `this`.
    async fn with_element(
        &self,
        page: PageId,
        reference: u32,
        function: &str,
        args: &[Value],
    ) -> Outcome {
        let element = self.element(page, reference)?;
        let node = self
            .on(
                &element.session,
                "DOM.resolveNode",
                json!({ "backendNodeId": element.node }),
            )
            .await;
        let node = match node {
            Err(CdpError::Refused { .. }) => return Err(ToolError::StaleRef(reference)),
            node => node?,
        };
        let guarded = format!(
            "function(...args) {{ return this.isConnected ? {{ value: ({function}).apply(this, args) }} : {{ detached: true }} }}"
        );
        let arguments: Vec<Value> = args.iter().map(|value| json!({ "value": value })).collect();
        let answer = self
            .on(
                &element.session,
                "Runtime.callFunctionOn",
                json!({ "objectId": node["object"]["objectId"], "functionDeclaration": guarded, "arguments": arguments, "returnByValue": true, "userGesture": true }),
            )
            .await?;
        let mut answer = script_value(answer)?;
        if answer["detached"] == true {
            return Err(ToolError::StaleRef(reference));
        }
        Ok(answer["value"].take())
    }

    /// The point in the page's own viewport where the element can be pressed.
    async fn point(&self, page: PageId, reference: u32) -> Outcome<(f64, f64)> {
        let hit = self
            .with_element(
                page,
                reference,
                "function() {
                    this.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
                    const box = [...this.getClientRects()].find(r => r.width && r.height);
                    if (!box) return { hidden: true };
                    const hit = this.getRootNode().elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
                    const label = hit?.closest?.('label')?.control;
                    if (!hit || this.contains(hit) || hit.contains(this) && hit.getRootNode() !== this.getRootNode() || label === this) return {};
                    return { by: hit.outerHTML.slice(0, hit.outerHTML.indexOf('>') + 1) };
                }",
                &[],
            )
            .await?;
        if hit["hidden"] == true {
            return Err(ToolError::NotUsable {
                reference,
                reason: "it has no visible box".into(),
            });
        }
        if let Some(by) = hit["by"].as_str() {
            return Err(ToolError::Covered {
                reference,
                by: by.to_owned(),
            });
        }
        let element = self.element(page, reference)?;
        let quads = self
            .on(
                &element.session,
                "DOM.getContentQuads",
                json!({ "backendNodeId": element.node }),
            )
            .await?;
        let quad: Vec<f64> = quads["quads"][0]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect();
        let mean = |offset: usize| quad.iter().skip(offset).step_by(2).sum::<f64>() / 4.0;
        let (x, y) = self.frame_offset(page, element.frame).await?;
        Ok((mean(0) + x, mean(1) + y))
    }

    /// Where a frame rendered by another process sits inside the page.
    async fn frame_offset(&self, page: PageId, mut id: String) -> Outcome<(f64, f64)> {
        let (mut x, mut y) = (0.0, 0.0);
        loop {
            let link = self.look(page, |page| {
                let frame = page.frames.get(&id)?;
                let parent = frame.parent.clone()?;
                Some((
                    frame.session.clone(),
                    page.frames.get(&parent)?.session.clone(),
                    parent,
                ))
            })?;
            let Some((session, outer, parent)) = link else {
                return Ok((x, y));
            };
            if session != outer {
                let owner = self
                    .on(&outer, "DOM.getFrameOwner", json!({ "frameId": id }))
                    .await?;
                let model = self
                    .on(
                        &outer,
                        "DOM.getBoxModel",
                        json!({ "backendNodeId": owner["backendNodeId"] }),
                    )
                    .await?;
                x += model["model"]["content"][0].as_f64().unwrap_or_default();
                y += model["model"]["content"][1].as_f64().unwrap_or_default();
            }
            id = parent;
        }
    }

    async fn click(&self, page: PageId, reference: u32) -> Outcome {
        let (x, y) = self.point(page, reference).await?;
        let session = self.look(page, |page| page.session.clone())?;
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let (button, count) = if kind == "mouseMoved" {
                ("none", 0)
            } else {
                ("left", 1)
            };
            self.on(&session, "Input.dispatchMouseEvent", json!({ "type": kind, "x": x * self.browser.scale, "y": y * self.browser.scale, "button": button, "clickCount": count })).await?;
        }
        Ok(json!({ "clicked": reference, "at": [x.round(), y.round()] }))
    }

    async fn fill(&self, page: PageId, reference: u32, text: String) -> Outcome {
        let problem = self
            .with_element(
                page,
                reference,
                "function() {
                    if (this.disabled) return 'it is disabled';
                    if (this.readOnly) return 'it is read-only';
                    this.focus();
                    if (this.isContentEditable) getSelection().selectAllChildren(this);
                    else if (this.select) this.select();
                    else return 'it does not hold text';
                }",
                &[],
            )
            .await?;
        if let Some(reason) = problem.as_str() {
            return Err(ToolError::NotUsable {
                reference,
                reason: reason.to_owned(),
            });
        }
        let session = self.element(page, reference)?.session;
        if text.is_empty() {
            self.key(&session, "Delete").await?;
        } else {
            self.on(&session, "Input.insertText", json!({ "text": text }))
                .await?;
        }
        let value = self
            .with_element(page, reference, "function() { return this.type === 'password' ? null : this.value ?? this.textContent }", &[])
            .await?;
        Ok(json!({ "filled": reference, "value": value }))
    }

    async fn press(&self, page: PageId, key: String) -> Outcome {
        let session = self.look(page, |page| page.session.clone())?;
        self.key(&session, &key).await?;
        Ok(json!({ "pressed": key }))
    }

    async fn key(&self, session: &str, key: &str) -> Outcome<()> {
        let (code, text) = match key {
            "Enter" => (13, "\r"),
            "Tab" => (9, ""),
            "Escape" => (27, ""),
            "Backspace" => (8, ""),
            "Delete" => (46, ""),
            "ArrowUp" => (38, ""),
            "ArrowDown" => (40, ""),
            // shortcut: named keys only, a full layout table when users type through this path
            _ => return Err(ToolError::UnknownKey(key.to_owned())),
        };
        for kind in [
            if text.is_empty() {
                "rawKeyDown"
            } else {
                "keyDown"
            },
            "keyUp",
        ] {
            self.on(session, "Input.dispatchKeyEvent", json!({ "type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code, "text": if kind == "keyDown" { text } else { "" } })).await?;
        }
        Ok(())
    }

    async fn select(&self, page: PageId, reference: u32, values: Vec<String>) -> Outcome {
        let chosen = self
            .with_element(
                page,
                reference,
                "function(values) {
                    if (!(this instanceof this.ownerDocument.defaultView.HTMLSelectElement)) return { problem: 'it is not a select list' };
                    const options = [...this.options];
                    const missing = values.filter(v => !options.some(o => o.value === v));
                    if (missing.length) return { problem: `no option has the value ${missing}; values are ${options.map(o => o.value)}` };
                    for (const option of options) option.selected = values.includes(option.value);
                    this.dispatchEvent(new Event('input', { bubbles: true }));
                    this.dispatchEvent(new Event('change', { bubbles: true }));
                    return { selected: [...this.selectedOptions].map(o => o.value) };
                }",
                &[json!(values)],
            )
            .await?;
        match chosen["problem"].as_str() {
            Some(reason) => Err(ToolError::NotUsable {
                reference,
                reason: reason.to_owned(),
            }),
            None => Ok(chosen),
        }
    }

    async fn scroll(&self, page: PageId, reference: Option<u32>, down: f64) -> Outcome {
        let (x, y) = match reference {
            Some(reference) => self.point(page, reference).await?,
            None => {
                let middle = self
                    .script(page, "[innerWidth / 2, innerHeight / 2]")
                    .await?;
                (
                    middle[0].as_f64().unwrap_or_default(),
                    middle[1].as_f64().unwrap_or_default(),
                )
            }
        };
        let session = self.look(page, |page| page.session.clone())?;
        self.on(&session, "Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": x * self.browser.scale, "y": y * self.browser.scale, "deltaX": 0, "deltaY": down })).await?;
        let place = self.script(page, "({ top: Math.round(scrollY), height: document.documentElement.scrollHeight, view: innerHeight })").await?;
        Ok(json!({ "scroll": place }))
    }

    async fn wait(&self, page: PageId, until: Until, within: Duration) -> Outcome {
        self.look(page, |_| ())?;
        let held = |ready: fn(&Page, &str) -> bool, wanted: String| async move {
            self.browser
                .until(within, |state| {
                    state
                        .pages
                        .get(&page)
                        .filter(|page| ready(page, &wanted))
                        .map(|_| ())
                })
                .await
        };
        let condition = match until {
            Until::Loaded => held(|page, _| !page.loading, String::new()).await,
            Until::Url(url) => held(|page, wanted| page.url == wanted, url).await,
            Until::HandedBack => {
                held(|page, _| page.control == Control::Agent, String::new()).await
            }
            Until::Present(selector) => {
                self.poll(
                    page,
                    format!("document.querySelector({})", json!(selector)),
                    within,
                )
                .await?
            }
            Until::Absent(selector) => {
                self.poll(
                    page,
                    format!("!document.querySelector({})", json!(selector)),
                    within,
                )
                .await?
            }
            Until::Script(script) => self.poll(page, script, within).await?,
        };
        condition.ok_or(ToolError::WaitTimeout)?;
        self.look(page, |page| json!({ "page": brief(page) }))
    }

    /// Checks inside the page, and starts over in the new document when the page navigates.
    async fn poll(&self, page: PageId, condition: String, within: Duration) -> Outcome<Option<()>> {
        let script = format!(
            "new Promise((done, fail) => {{ const check = () => {{ try {{ ({condition}) ? done(true) : setTimeout(check, 50) }} catch (e) {{ fail(e) }} }}; check() }})"
        );
        let polling = async {
            loop {
                match self.script_within(page, &script, within + ANSWER).await {
                    Err(ToolError::Protocol(CdpError::Refused { .. })) => {
                        tokio::time::sleep(Duration::from_millis(50)).await
                    }
                    other => return other,
                }
            }
        };
        match tokio::time::timeout(within, polling).await {
            Ok(outcome) => outcome.map(|_| Some(())),
            Err(_) => Ok(None),
        }
    }

    async fn script(&self, page: PageId, expression: &str) -> Outcome {
        self.script_within(page, expression, ANSWER).await
    }

    async fn script_within(&self, page: PageId, expression: &str, within: Duration) -> Outcome {
        let session = self.look(page, |page| page.session.clone())?;
        let params = json!({ "expression": expression, "awaitPromise": true, "returnByValue": true, "userGesture": true });
        script_value(
            self.browser
                .cdp
                .call(&session, "Runtime.evaluate", params, within)
                .await?,
        )
    }

    async fn evaluate(&self, page: PageId, script: String) -> Outcome {
        Ok(json!({ "value": self.script(page, &script).await? }))
    }

    async fn screenshot(&self, page: PageId, reference: Option<u32>) -> Outcome {
        let session = self.look(page, |page| page.session.clone())?;
        let mut params = json!({ "format": "png", "optimizeForSpeed": true });
        if let Some(reference) = reference {
            self.point(page, reference).await?;
            let element = self.element(page, reference)?;
            let model = self
                .on(
                    &element.session,
                    "DOM.getBoxModel",
                    json!({ "backendNodeId": element.node }),
                )
                .await?;
            let (x, y) = self.frame_offset(page, element.frame).await?;
            let corner = |at: usize| model["model"]["border"][at].as_f64().unwrap_or_default();
            params["clip"] = json!({ "x": corner(0) + x, "y": corner(1) + y, "width": corner(4) - corner(0), "height": corner(5) - corner(1), "scale": 1 });
        }
        let shot = self.on(&session, "Page.captureScreenshot", params).await?;
        let png = BASE64_STANDARD
            .decode(shot["data"].as_str().unwrap_or_default())
            .unwrap_or_default();
        Ok(json!({ "png_bytes": png.len(), "png": shot["data"] }))
    }

    async fn upload(&self, page: PageId, reference: u32, files: Vec<PathBuf>) -> Outcome {
        let element = self.element(page, reference)?;
        let answer = self
            .on(
                &element.session,
                "DOM.setFileInputFiles",
                json!({ "files": files, "backendNodeId": element.node }),
            )
            .await;
        match answer {
            Err(CdpError::Refused { message, .. }) => Err(ToolError::NotUsable {
                reference,
                reason: message,
            }),
            answer => answer
                .map(|_| json!({ "uploaded": files }))
                .map_err(Into::into),
        }
    }

    async fn snapshot(&self, page: PageId) -> Outcome {
        self.look(page, |page| {
            if page.crashed {
                Err(ToolError::PageCrashed)
            } else {
                Ok(())
            }
        })??;
        if let Some(dialog) = self.look(page, |page| page.dialog.clone())? {
            return Err(ToolError::DialogOpen(dialog));
        }
        let root = self.look(page, |page| page.target.clone())?;
        let mut lines = Vec::new();
        self.outline(page, root, 0, &mut lines).await?;
        self.look(
            page,
            |page| json!({ "page": brief(page), "untrusted_page_content": lines.join("\n") }),
        )
    }

    async fn outline(
        &self,
        page: PageId,
        id: String,
        depth: usize,
        lines: &mut Vec<String>,
    ) -> Outcome<()> {
        let frame = self.look(page, |page| page.frames.get(&id).cloned())?;
        let Some(frame) = frame else { return Ok(()) };
        let mut tree = self
            .on(
                &frame.session,
                "Accessibility.getFullAXTree",
                json!({ "frameId": id }),
            )
            .await?;
        let nodes: Vec<Value> = tree["nodes"]
            .as_array_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        let mut inner = Vec::new();
        for (child, _) in self.look(page, |page| {
            page.frames
                .iter()
                .filter(|(_, f)| f.parent.as_ref() == Some(&id))
                .map(|(id, f)| (id.clone(), f.clone()))
                .collect::<Vec<_>>()
        })? {
            if let Ok(owner) = self
                .on(
                    &frame.session,
                    "DOM.getFrameOwner",
                    json!({ "frameId": child }),
                )
                .await
            {
                inner.push((owner["backendNodeId"].as_i64().unwrap_or_default(), child));
            }
        }
        let by_id: std::collections::HashMap<&str, &Value> = nodes
            .iter()
            .filter_map(|node| Some((node["nodeId"].as_str()?, node)))
            .collect();
        let mut stack: Vec<(&Value, usize)> = nodes
            .first()
            .map(|root| (root, depth))
            .into_iter()
            .collect();
        while let Some((node, depth)) = stack.pop() {
            let backend = node["backendDOMNodeId"].as_i64().unwrap_or_default();
            let described = describe(node);
            let deeper = depth + usize::from(described.is_some());
            if let Some((mut line, wants_ref)) = described {
                if wants_ref {
                    let element = Element {
                        frame: id.clone(),
                        loader: frame.loader.clone(),
                        session: frame.session.clone(),
                        node: backend,
                    };
                    let mut state = self.browser.state();
                    if let Some(page) = state.pages.get_mut(&page) {
                        line = format!("{line} [ref={}]", page.reference(element));
                    }
                }
                lines.push(format!("{}- {line}", "  ".repeat(depth)));
            }
            if let Some((_, child)) = inner.iter().find(|(owner, _)| *owner == backend) {
                Box::pin(self.outline(page, child.clone(), deeper, lines)).await?;
            }
            // A control's name already says what its text children say.
            if described_by_name(node) {
                continue;
            }
            let children = node["childIds"].as_array().into_iter().flatten().rev();
            stack.extend(children.filter_map(|id| Some((*by_id.get(id.as_str()?)?, deeper))));
        }
        Ok(())
    }
}

const CONTROLS: [&str; 17] = [
    "button",
    "checkbox",
    "combobox",
    "link",
    "listbox",
    "menuitem",
    "option",
    "radio",
    "searchbox",
    "slider",
    "spinbutton",
    "switch",
    "tab",
    "textbox",
    "treeitem",
    "menuitemcheckbox",
    "menuitemradio",
];

fn described_by_name(node: &Value) -> bool {
    matches!(
        node["role"]["value"].as_str(),
        Some("button" | "link" | "option" | "heading" | "tab" | "menuitem")
    ) && node["name"]["value"]
        .as_str()
        .is_some_and(|name| !name.is_empty())
}

/// One outline line and whether the element gets a reference, or `None` for pure structure.
fn describe(node: &Value) -> Option<(String, bool)> {
    let role = node["role"]["value"].as_str().unwrap_or_default();
    let name = node["name"]["value"].as_str().unwrap_or_default().trim();
    if node["ignored"] == true
        || matches!(role, "InlineTextBox" | "none" | "LineBreak" | "ListMarker")
    {
        return None;
    }
    if role == "StaticText" {
        return (!name.is_empty()).then(|| (format!("text {}", json!(name)), false));
    }
    let property = |wanted: &str| {
        node["properties"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["name"] == wanted)
            .map(|p| p["value"]["value"].clone())
    };
    let is = |wanted: &str| matches!(property(wanted), Some(Value::Bool(true)));
    let control = CONTROLS.contains(&role) || (is("focusable") && role != "RootWebArea");
    if !control
        && name.is_empty()
        && matches!(
            role,
            "generic" | "paragraph" | "div" | "LabelText" | "Section"
        )
    {
        return None;
    }
    let mut line = role.to_owned();
    if !name.is_empty() {
        line += &format!(" {}", json!(name));
    }
    for state in [
        "focused", "disabled", "required", "readonly", "busy", "modal",
    ] {
        if is(state) {
            line += &format!(" {state}");
        }
    }
    for state in ["checked", "expanded", "selected", "invalid"] {
        if let Some(value) =
            property(state).filter(|value| *value != json!("false") && !value.is_null())
        {
            line += &format!(
                " {state}={}",
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned)
            );
        }
    }
    if let Some(value) = node["value"]["value"].as_str() {
        let hidden = !value.is_empty() && value.chars().all(|c| c == '\u{2022}');
        line += &format!(" value={}", json!(if hidden { "(hidden)" } else { value }));
    }
    Some((line, control))
}

fn brief(page: &Page) -> Value {
    json!({
        "id": page.id, "url": page.url, "title": page.title, "status": page.status, "loading": page.loading, "crashed": page.crashed,
        "opener": page.opener, "control": page.control, "dialog": page.dialog,
    })
}

fn script_value(mut answer: Value) -> Outcome {
    match answer.get("exceptionDetails") {
        Some(details) => {
            let description = details
                .pointer("/exception/description")
                .or_else(|| details.pointer("/exception/value"))
                .or_else(|| details.get("text"));
            Err(ToolError::Script(
                description
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
                    .to_owned(),
            ))
        }
        None => Ok(answer["result"]["value"].take()),
    }
}
