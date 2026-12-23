//! One browser process, its isolated profiles and its pages, kept in step with protocol events.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use serde::Serialize;
use serde_json::{Value, json};
use tokio::{process::Child, sync::watch};

use crate::{
    cdp::{Cdp, CdpError, Event},
    engine::{self, Drawing, EngineError, Launch},
};

const ANSWER: Duration = Duration::from_secs(10);

pub type PageId = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Agent,
    User,
}

#[derive(Debug, Clone, Serialize)]
pub struct Dialog {
    pub kind: String,
    pub message: String,
    pub default: String,
    #[serde(skip)]
    pub session: String,
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub session: String,
    pub parent: Option<String>,
    /// Identifies the document; a navigation replaces it.
    pub loader: String,
    pub url: String,
}

/// An element as the browser names it, valid while its document lives.
#[derive(Debug, Clone)]
pub struct Element {
    pub frame: String,
    pub loader: String,
    pub session: String,
    pub node: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub source: &'static str,
    pub level: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Download {
    pub id: String,
    pub url: String,
    pub name: String,
    pub state: String,
    pub received: u64,
    #[serde(skip)]
    pub frame: String,
}

pub struct Page {
    pub id: PageId,
    pub target: String,
    pub context: String,
    pub session: String,
    pub opener: Option<PageId>,
    pub url: String,
    pub title: String,
    pub loading: bool,
    /// The HTTP status of the page's own document.
    pub status: Option<i64>,
    pub crashed: bool,
    /// False until its events are on; commands sent before that race with the page's own start.
    pub ready: bool,
    pub control: Control,
    pub dialog: Option<Dialog>,
    pub file_chooser: Option<i64>,
    /// The last address for another program that the page asked the browser to open.
    pub left_for: Option<String>,
    pub frames: HashMap<String, Frame>,
    pub logs: Vec<LogLine>,
    elements: BTreeMap<u32, Element>,
    refs: HashMap<(String, i64), u32>,
    requests: HashMap<String, String>,
}

impl Page {
    /// The same node keeps the same reference for as long as its document lives.
    pub fn reference(&mut self, element: Element) -> u32 {
        let key = (element.session.clone(), element.node);
        if let Some(known) = self.refs.get(&key) {
            return *known;
        }
        let number = self
            .elements
            .last_key_value()
            .map_or(1, |(last, _)| last + 1);
        self.refs.insert(key, number);
        self.elements.insert(number, element);
        number
    }

    /// `None` when the document the reference came from is gone.
    pub fn element(&self, number: u32) -> Option<Element> {
        let element = self.elements.get(&number)?;
        let frame = self.frames.get(&element.frame)?;
        (frame.loader == element.loader && frame.session == element.session)
            .then(|| element.clone())
    }

    fn log(&mut self, source: &'static str, level: &str, text: String, url: Option<String>) {
        self.logs.push(LogLine {
            source,
            level: level.to_owned(),
            text,
            url,
        });
    }
}

#[derive(Default)]
pub struct State {
    pub pages: BTreeMap<PageId, Page>,
    pub downloads: Vec<Download>,
    sessions: HashMap<String, PageId>,
    next_page: PageId,
}

impl State {
    pub fn page_mut(&mut self, session: &str) -> Option<&mut Page> {
        self.pages.get_mut(self.sessions.get(session)?)
    }

    /// Applies one protocol event; returns whether anything observable changed.
    pub fn apply(&mut self, event: &Event) -> bool {
        let p = &event.params;
        let text = |pointer: &str| {
            p.pointer(pointer)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match event.method.as_str() {
            "Target.attachedToTarget" => {
                let session = text("/sessionId");
                match text("/targetInfo/type").as_str() {
                    "page" => {
                        self.next_page += 1;
                        let id = self.next_page;
                        let opener = text("/targetInfo/openerId");
                        let opener = self
                            .pages
                            .values()
                            .find(|page| page.target == opener)
                            .map(|page| page.id);
                        self.sessions.insert(session.clone(), id);
                        self.pages.insert(
                            id,
                            Page {
                                id,
                                opener,
                                session,
                                target: text("/targetInfo/targetId"),
                                context: text("/targetInfo/browserContextId"),
                                url: text("/targetInfo/url"),
                                title: text("/targetInfo/title"),
                                loading: false,
                                status: None,
                                crashed: false,
                                ready: false,
                                control: Control::Agent,
                                dialog: None,
                                file_chooser: None,
                                left_for: None,
                                frames: HashMap::new(),
                                logs: Vec::new(),
                                elements: BTreeMap::new(),
                                refs: HashMap::new(),
                                requests: HashMap::new(),
                            },
                        );
                    }
                    "iframe" => {
                        if let Some(&owner) = self.sessions.get(&event.session) {
                            self.sessions.insert(session, owner);
                        }
                    }
                    _ => return false,
                }
            }
            "Target.detachedFromTarget" => {
                let session = text("/sessionId");
                if let Some(id) = self.sessions.remove(&session)
                    && self
                        .pages
                        .get(&id)
                        .is_some_and(|page| page.session == session)
                {
                    self.pages.remove(&id);
                }
            }
            "Target.targetInfoChanged" => {
                let target = text("/targetInfo/targetId");
                if let Some(page) = self.pages.values_mut().find(|page| page.target == target) {
                    page.url = text("/targetInfo/url");
                    page.title = text("/targetInfo/title");
                }
            }
            "Target.targetCrashed" => {
                let target = text("/targetId");
                if let Some(page) = self.pages.values_mut().find(|page| page.target == target) {
                    page.crashed = true;
                    page.loading = false;
                }
            }
            "Browser.downloadWillBegin" => self.downloads.push(Download {
                id: text("/guid"),
                url: text("/url"),
                name: text("/suggestedFilename"),
                state: "inProgress".into(),
                received: 0,
                frame: text("/frameId"),
            }),
            "Browser.downloadProgress" => {
                let id = text("/guid");
                if let Some(download) = self.downloads.iter_mut().find(|download| download.id == id)
                {
                    download.state = text("/state");
                    download.received = p["receivedBytes"].as_f64().unwrap_or_default() as u64;
                }
            }
            _ => {
                let Some(page) = self.page_mut(&event.session) else {
                    return false;
                };
                return page.apply(event);
            }
        }
        true
    }
}

impl Page {
    fn apply(&mut self, event: &Event) -> bool {
        let p = &event.params;
        let text = |pointer: &str| {
            p.pointer(pointer)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match event.method.as_str() {
            "Page.frameNavigated" => {
                let id = text("/frame/id");
                let parent = p
                    .pointer("/frame/parentId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if id == self.target {
                    self.crashed = false;
                    self.url = text("/frame/url");
                }
                // A cross-site frame's own session reports no parent; keep the one its embedder gave.
                let parent =
                    parent.or_else(|| self.frames.get(&id).and_then(|frame| frame.parent.clone()));
                self.frames.insert(
                    id,
                    Frame {
                        session: event.session.clone(),
                        parent,
                        loader: text("/frame/loaderId"),
                        url: text("/frame/url"),
                    },
                );
            }
            "Page.navigatedWithinDocument" => {
                if text("/frameId") == self.target {
                    self.url = text("/url");
                }
            }
            "Page.frameAttached" => {
                self.frames.insert(
                    text("/frameId"),
                    Frame {
                        session: event.session.clone(),
                        parent: Some(text("/parentFrameId")),
                        loader: String::new(),
                        url: String::new(),
                    },
                );
            }
            "Page.frameDetached" if text("/reason") == "remove" => {
                self.frames.remove(&text("/frameId"));
            }
            "Page.frameRequestedNavigation" => {
                let url = text("/url");
                let inside = ["http:", "https:", "about:", "blob:", "data:", "javascript:"];
                if inside.iter().any(|scheme| url.starts_with(scheme)) {
                    return false;
                }
                self.left_for = Some(url);
            }
            "Page.frameStartedLoading" | "Page.frameStartedNavigating"
                if text("/frameId") == self.target =>
            {
                self.loading = true
            }
            "Page.frameStoppedLoading" if text("/frameId") == self.target => self.loading = false,
            "Page.javascriptDialogOpening" => {
                self.dialog = Some(Dialog {
                    kind: text("/type"),
                    message: text("/message"),
                    default: text("/defaultPrompt"),
                    session: event.session.clone(),
                });
            }
            "Page.javascriptDialogClosed" => self.dialog = None,
            "Page.fileChooserOpened" => self.file_chooser = p["backendNodeId"].as_i64(),
            "Runtime.consoleAPICalled" => {
                let parts: Vec<String> = p["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|arg| match (&arg["value"], &arg["description"]) {
                        (Value::String(value), _) => value.clone(),
                        (Value::Null, Value::String(description)) => description.clone(),
                        (value, _) => value.to_string(),
                    })
                    .collect();
                self.log("console", &text("/type"), parts.join(" "), None);
            }
            "Runtime.exceptionThrown" => {
                let description = text("/exceptionDetails/exception/description");
                let description = if description.is_empty() {
                    text("/exceptionDetails/text")
                } else {
                    description
                };
                self.log("exception", "error", description, None);
            }
            "Network.requestWillBeSent" => {
                self.requests.insert(
                    text("/requestId"),
                    format!("{} {}", text("/request/method"), text("/request/url")),
                );
                return false;
            }
            "Network.responseReceived" => {
                let status = p
                    .pointer("/response/status")
                    .and_then(Value::as_i64)
                    .unwrap_or_default();
                if text("/type") == "Document" && text("/frameId") == self.target {
                    self.status = Some(status);
                }
                if status < 400 {
                    return false;
                }
                let request = self.requests.get(&text("/requestId")).cloned();
                self.log(
                    "network",
                    "error",
                    format!("HTTP {status} {}", text("/response/statusText")),
                    request,
                );
            }
            "Network.loadingFailed" => {
                let request = self.requests.remove(&text("/requestId"));
                self.log("network", "error", text("/errorText"), request);
            }
            _ => return false,
        }
        true
    }
}

pub struct Browser {
    pub cdp: Arc<Cdp>,
    state: Arc<Mutex<State>>,
    changed: Arc<watch::Sender<()>>,
    process: tokio::sync::Mutex<Child>,
    pub pid: u32,
    profile: tempfile::TempDir,
    pub scale: f64,
    pub drawing: Drawing,
    /// Pages draw only when told to; set before the first page is made.
    pub paced: bool,
}

impl Browser {
    pub async fn start(
        path: &Path,
        extra: &[String],
        drawing: Drawing,
        scale: f64,
    ) -> Result<Self, EngineError> {
        let profile = tempfile::tempdir().map_err(|source| EngineError::Start {
            path: path.to_owned(),
            source,
        })?;
        let (process, writer, reader) = engine::start(Launch {
            path,
            profile: profile.path(),
            drawing: &drawing,
            extra,
        })?;
        let state = Arc::new(Mutex::new(State::default()));
        let changed = Arc::new(watch::channel(()).0);
        let (applying, changing, asked) = (state.clone(), changed.clone(), drawing.clone());
        let runtime = tokio::runtime::Handle::current();
        let cdp = Cdp::start(writer, reader, move |cdp, event| {
            if applying.lock().unwrap().apply(event) {
                changing.send_replace(());
            }
            if event.method == "Target.attachedToTarget" {
                let session = event.params["sessionId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let kind = event
                    .params
                    .pointer("/targetInfo/type")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let (cdp, state, changed, drawing) = (
                    cdp.clone(),
                    applying.clone(),
                    changing.clone(),
                    asked.clone(),
                );
                let kind = kind.to_owned();
                runtime.spawn(async move {
                    prepare(cdp, state, session, kind, drawing, scale).await;
                    changed.send_replace(());
                });
            }
        });
        let pid = process.id().unwrap_or_default();
        Ok(Self {
            cdp,
            state,
            changed,
            process: process.into(),
            pid,
            profile,
            scale,
            drawing,
            paced: false,
        })
    }

    /// Follows every page, including ones that pages open themselves.
    pub async fn follow_pages(&self) -> Result<String, CdpError> {
        let version = self.browser("Browser.getVersion", json!({})).await?;
        self.browser("Target.setAutoAttach", auto_attach()).await?;
        self.browser("Target.setDiscoverTargets", json!({ "discover": true }))
            .await?;
        Ok(version["product"].as_str().unwrap_or_default().to_owned())
    }

    /// An empty profile of its own: no cookies, storage or cache shared with any other.
    pub async fn new_context(&self) -> Result<String, CdpError> {
        let context = self
            .browser("Target.createBrowserContext", json!({}))
            .await?;
        let context = context["browserContextId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let folder = self.downloads(&context);
        std::fs::create_dir_all(&folder).expect("the profile folder is writable");
        self.browser(
            "Browser.setDownloadBehavior",
            json!({ "behavior": "allowAndName", "browserContextId": context, "downloadPath": folder, "eventsEnabled": true }),
        )
        .await?;
        Ok(context)
    }

    pub fn downloads(&self, context: &str) -> PathBuf {
        self.profile.path().join("mia-downloads").join(context)
    }

    pub async fn new_page(&self, context: &str, url: &str) -> Result<PageId, CdpError> {
        let created = self
            .browser(
                "Target.createTarget",
                json!({ "url": url, "browserContextId": context, "newWindow": true, "enableBeginFrameControl": self.paced }),
            )
            .await?;
        let target = created["targetId"].as_str().unwrap_or_default().to_owned();
        let page = self
            .until(ANSWER, |state| {
                state
                    .pages
                    .values()
                    .find(|page| page.ready && page.target == target)
                    .map(|page| page.id)
            })
            .await;
        page.ok_or(CdpError::Timeout {
            method: "Target.attachedToTarget".into(),
            after: ANSWER,
        })
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Waits until `ready` finds what it looks for, checking after every change.
    pub async fn until<T>(
        &self,
        within: Duration,
        ready: impl Fn(&State) -> Option<T>,
    ) -> Option<T> {
        let mut changes = self.changed.subscribe();
        tokio::time::timeout(within, async {
            loop {
                changes.mark_unchanged();
                if let Some(found) = ready(&self.state()) {
                    return Some(found);
                }
                if changes.changed().await.is_err() {
                    return None;
                }
            }
        })
        .await
        .unwrap_or_default()
    }

    /// Gives a page to the user or back to the agent; running agent calls notice at once.
    pub fn give(&self, page: PageId, control: Control) {
        if let Some(page) = self.state().pages.get_mut(&page) {
            page.control = control;
        }
        self.changed.send_replace(());
    }

    async fn browser(&self, method: &str, params: Value) -> Result<Value, CdpError> {
        self.cdp.call("", method, params, ANSWER).await
    }

    /// How the browser process ended, if it has.
    pub async fn exit(&self) -> Option<std::process::ExitStatus> {
        self.process.lock().await.try_wait().ok().flatten()
    }
}

fn physical(length: u32, scale: f64) -> u32 {
    (f64::from(length) * scale).round() as u32
}

fn auto_attach() -> Value {
    json!({
        "autoAttach": true,
        "waitForDebuggerOnStart": true,
        "flatten": true,
        "filter": [{ "type": "page" }, { "type": "iframe" }],
    })
}

/// Turns on the events the state needs, then lets the paused target run.
async fn prepare(
    cdp: Arc<Cdp>,
    state: Arc<Mutex<State>>,
    session: String,
    kind: String,
    drawing: Drawing,
    scale: f64,
) {
    let mut commands = vec![
        ("Page.enable", json!({})),
        ("Runtime.enable", json!({})),
        ("Network.enable", json!({})),
        ("DOM.enable", json!({})),
        ("Target.setAutoAttach", auto_attach()),
    ];
    if kind == "page" {
        commands.push((
            "Page.setInterceptFileChooserDialog",
            json!({ "enabled": true }),
        ));
        commands.push((
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": true }),
        ));
        if let Drawing::Captured { width, height } = drawing {
            // The screencast copies the view's real pixels, so the view gets the physical size and the
            // page is laid out in CSS pixels and scaled up into it.
            let window = cdp
                .call(&session, "Browser.getWindowForTarget", json!({}), ANSWER)
                .await
                .unwrap_or_default();
            let contents = json!({ "windowId": window["windowId"], "width": physical(width, scale), "height": physical(height, scale) });
            if let Err(error) = cdp
                .call(&session, "Browser.setContentsSize", contents, ANSWER)
                .await
            {
                eprintln!("{error}");
            }
            commands.push((
                "Emulation.setDeviceMetricsOverride",
                json!({ "width": width, "height": height, "deviceScaleFactor": scale, "scale": scale, "mobile": false, "dontSetVisibleSize": true }),
            ));
        }
    }
    commands.push(("Runtime.runIfWaitingForDebugger", json!({})));
    let sent: Vec<_> = commands
        .into_iter()
        .map(|(method, params)| cdp.send(&session, method, params))
        .collect();
    for answer in sent {
        if let Err(CdpError::Refused { method, message }) = answer.await {
            eprintln!("{kind} {session}: {method}: {message}");
        }
    }
    // A document that was there before the events were turned on announces itself only here.
    let tree = cdp
        .call(&session, "Page.getFrameTree", json!({}), ANSWER)
        .await
        .unwrap_or_default();
    let frame = tree["frameTree"]["frame"].clone();
    let mut state = state.lock().unwrap();
    let Some(page) = state.page_mut(&session) else {
        return;
    };
    page.ready = true;
    if let Some(id) = frame["id"].as_str()
        && page
            .frames
            .get(id)
            .is_none_or(|known| known.session != session)
    {
        let params = json!({ "frame": frame });
        page.apply(&Event {
            session,
            method: "Page.frameNavigated".into(),
            params,
            at: std::time::Instant::now(),
        });
    }
}
