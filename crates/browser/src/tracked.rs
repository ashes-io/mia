//! What is known about one page.

use std::collections::{HashMap, VecDeque};

use mia_display::WindowId;
use mia_domain::SessionId;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    Control, Dialog, Page, Refusal, WantsFiles,
    address::INSIDE,
    protocol::{BLANK, ChooserMode, Disposition, Event, Frame, Link, Target, Told},
    state::Task,
};

/// How many lines of a page's log are kept.
const LOG: usize = 200;

/// A page with everything that acting on it takes.
pub struct Tracked {
    pub page: Page,
    pub owner: SessionId,
    pub target: String,
    /// What the browser calls its profile.
    pub context: Option<String>,
    pub link: Link,
    /// It was opened to be looked at later, such as with the middle mouse button.
    pub behind: bool,
    /// It has asked for a page behind it that is not here yet.
    pub wants_behind: bool,
    /// The window that shows it. Unknown until the page is prepared.
    pub window: Option<WindowId>,
    /// How many answers about its title and history are still to come.
    pub lookups: usize,
    /// How many pages it is opening that are not here yet.
    pub opening: usize,
    /// The entries before and after this one in the page's history.
    pub back: Option<i64>,
    pub forward: Option<i64>,
    /// The HTTP status of the page's own document.
    pub status: Option<i64>,
    pub frames: HashMap<String, FrameState>,
    /// The file field that `Page::wants_files` is about.
    pub file_field: Option<(Link, i64)>,
    /// Why the page did not go where it last wanted to.
    pub kept_from: Option<Refusal>,
    /// An agent's action is under way.
    pub busy: bool,
    pub log: VecDeque<LogLine>,
    /// How many earlier lines are no longer in the log.
    pub log_lost: usize,
    elements: HashMap<u32, Element>,
    numbers: HashMap<Element, u32>,
    last_number: u32,
    requests: HashMap<String, String>,
}

#[derive(Clone)]
pub struct FrameState {
    pub link: Link,
    pub parent: Option<String>,
    pub document: String,
}

/// An element as the browser names it. Valid while its document lives.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Element {
    pub frame: String,
    pub document: String,
    pub link: Link,
    pub node: i64,
}

#[derive(Clone, Serialize)]
pub struct LogLine {
    source: &'static str,
    level: String,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<String>,
}

impl Tracked {
    pub fn new(page: Page, owner: SessionId, target: Target, link: Link) -> Self {
        Self {
            page,
            owner,
            target: target.target_id,
            context: target.browser_context_id,
            link,
            behind: false,
            wants_behind: false,
            window: None,
            lookups: 0,
            opening: 0,
            back: None,
            forward: None,
            status: None,
            frames: HashMap::new(),
            file_field: None,
            kept_from: None,
            busy: false,
            log: VecDeque::new(),
            log_lost: 0,
            elements: HashMap::new(),
            numbers: HashMap::new(),
            last_number: 0,
            requests: HashMap::new(),
        }
    }

    /// Names the document that the page shows.
    pub fn document(&self) -> String {
        let frame = self.frames.get(&self.target);
        frame
            .map(|frame| frame.document.clone())
            .unwrap_or_default()
    }

    /// Whether nothing is under way that the browser has told of.
    pub fn is_settled(&self) -> bool {
        let is_known = self.window.is_some() && self.lookups == 0;
        is_known && self.opening == 0 && !self.page.loading
    }

    /// Whether the agent may act on the page.
    pub fn held_by_agent(&self) -> Result<(), Refusal> {
        match self.page.control {
            Control::Agent => Ok(()),
            Control::User { .. } => Err(Refusal::UserHasControl(self.page.id)),
        }
    }

    /// The page has the files it wanted, or will not get any.
    pub fn files_given(&mut self) {
        self.page.wants_files = None;
        self.file_field = None;
    }

    /// The page in a few words for the agent.
    pub fn brief(&self) -> Value {
        let page = &self.page;
        let mut brief = json!({
            "id": page.id,
            "address": page.address,
            "untrusted_title": page.title,
        });
        if let Some(status) = self.status {
            brief["http_status"] = status.into();
        }
        if let Some(opener) = page.opener {
            brief["opened_by"] = opener.0.into();
        }
        if let Some(dialog) = &page.dialog {
            brief["dialog"] = json!({
                "kind": dialog.kind,
                "untrusted_message": dialog.message,
                "untrusted_suggestion": dialog.suggested,
            });
        }
        if let Control::User { .. } = page.control {
            brief["control"] = "user".into();
        }
        let facts = [
            ("loading", page.loading),
            ("crashed", page.crashed),
            ("wants_files", page.wants_files.is_some()),
        ];
        for (name, _) in facts.iter().filter(|(_, is_so)| *is_so) {
            brief[*name] = true.into();
        }
        brief
    }

    pub fn set_history(&mut self, history: &Value) {
        let current = history["currentIndex"].as_u64().unwrap_or_default() as usize;
        let entry = |index: Option<usize>| {
            let entry = &history["entries"][index?];
            // Nobody wants to go back to the empty page that a page is before it shows anything.
            let is_empty = entry["url"].as_str()?.starts_with(BLANK);
            entry["id"].as_i64().filter(|_| !is_empty)
        };
        self.back = entry(current.checked_sub(1));
        self.forward = entry(Some(current + 1));
        let title = history["entries"][current]["title"].as_str();
        self.page.title = title.unwrap_or_default().to_owned();
        self.page.can_go_back = self.back.is_some();
        self.page.can_go_forward = self.forward.is_some();
    }

    pub fn hear(&mut self, link: &Link, event: Event) -> Option<Task> {
        match event {
            Event::FrameAttached {
                frame_id,
                parent_frame_id,
            } => {
                let frame = FrameState {
                    link: link.clone(),
                    parent: Some(parent_frame_id),
                    document: String::new(),
                };
                self.frames.insert(frame_id, frame);
                return None;
            }
            Event::FrameNavigated { frame } => {
                if frame.id != self.target {
                    self.set_document(link, &frame);
                    return None;
                }
                self.page.crashed = false;
                self.files_given();
                self.page.address = frame.address();
                self.requests.clear();
                self.elements.clear();
                self.numbers.clear();
                self.set_document(link, &frame);
                return Some(Task::LookUp(self.page.id, link.clone()));
            }
            Event::MovedWithinDocument { frame_id, url } if frame_id == self.target => {
                self.page.address = url;
                return Some(Task::LookUp(self.page.id, link.clone()));
            }
            Event::FrameDetached { frame_id, reason } => {
                // The other reason is that another process draws it from now on.
                if reason == "remove" {
                    self.frames.remove(&frame_id);
                }
                return None;
            }
            Event::NavigationRequested { url, disposition } => {
                self.wants_behind |= disposition != Disposition::Here;
                let is_inside = INSIDE.iter().any(|scheme| url.starts_with(scheme));
                return (!is_inside).then(|| self.led_out(url));
            }
            Event::Told { payload } => {
                return match serde_json::from_str(&payload).ok()? {
                    Told::LedOut(address) => Some(self.led_out(address)),
                    Told::Menu(menu) => Some(Task::OpenMenu(self.page.id, menu)),
                };
            }
            Event::PasswordWanted { request_id } => {
                return Some(Task::Decline {
                    link: link.clone(),
                    request: request_id,
                });
            }
            // Without a gesture of the user the browser may not let it.
            Event::WindowOpened { user_gesture } => {
                self.opening += usize::from(user_gesture);
                return None;
            }
            Event::LoadingStarted { frame_id } if frame_id == self.target => {
                self.page.loading = true;
            }
            Event::LoadingStopped { frame_id } if frame_id == self.target => {
                self.page.loading = false;
                return Some(Task::LookUp(self.page.id, link.clone()));
            }
            Event::DialogOpened {
                r#type,
                message,
                default_prompt,
            } => {
                self.page.dialog = Some(Dialog {
                    kind: r#type,
                    message,
                    suggested: default_prompt,
                });
            }
            Event::DialogClosed {} => {
                self.page.dialog = None;
                return Some(Task::Uncovered(self.page.id));
            }
            Event::FilesWanted {
                mode,
                backend_node_id,
            } => {
                self.file_field = backend_node_id.map(|node| (link.clone(), node));
                self.page.wants_files = Some(match mode {
                    ChooserMode::SelectSingle => WantsFiles::One,
                    ChooserMode::SelectMultiple => WantsFiles::Many,
                });
            }
            Event::RequestPaused {
                request_id,
                frame_id,
                request,
            } => {
                let link = link.clone();
                return Some(if frame_id == self.target {
                    Task::Guard {
                        page: self.page.id,
                        link,
                        request: request_id,
                        address: request.url,
                    }
                } else {
                    Task::LetPass {
                        link,
                        request: request_id,
                    }
                });
            }
            event => {
                self.hear_log(event);
                return None;
            }
        }
        Some(Task::Tell(self.page.id))
    }

    fn led_out(&mut self, address: String) -> Task {
        self.kept_from = Some(Refusal::OtherProgram(address.clone()));
        Task::LedOut(self.page.id, address)
    }

    /// Takes in what a developer would look for in the browser's console.
    fn hear_log(&mut self, event: Event) {
        match event {
            Event::Console { r#type, args } => {
                let texts = args
                    .iter()
                    .map(|arg| match (&arg["value"], &arg["description"]) {
                        (Value::String(text), _) | (Value::Null, Value::String(text)) => {
                            text.clone()
                        }
                        (value, _) => value.to_string(),
                    });
                let text = texts.collect::<Vec<_>>().join(" ");
                self.log("console", &r#type, text, None);
            }
            Event::Exception { exception_details } => {
                let description = exception_details.pointer("/exception/description");
                let text = description.or(exception_details.get("text"));
                let text = text.and_then(Value::as_str).unwrap_or_default().to_owned();
                self.log("exception", "error", text, None);
            }
            Event::RequestSent {
                request_id,
                request,
            } => {
                let request = format!("{} {}", request.method, request.url);
                self.requests.insert(request_id, request);
            }
            Event::Response {
                request_id,
                r#type,
                frame_id,
                response,
            } => {
                if r#type == "Document" && frame_id == self.target {
                    self.status = Some(response.status);
                }
                if response.status >= 400 {
                    let request = self.requests.get(&request_id).cloned();
                    let text = format!("HTTP {} {}", response.status, response.status_text);
                    self.log("network", "error", text, request);
                }
            }
            Event::RequestFinished { request_id } => drop(self.requests.remove(&request_id)),
            Event::RequestFailed {
                request_id,
                error_text,
            } => {
                let request = self.requests.remove(&request_id);
                self.log("network", "error", error_text, request);
            }
            _ => {}
        }
    }

    fn log(&mut self, source: &'static str, level: &str, text: String, request: Option<String>) {
        if self.log.len() == LOG {
            self.log.pop_front();
            self.log_lost += 1;
        }
        self.log.push_back(LogLine {
            source,
            level: level.to_owned(),
            text,
            request,
        });
    }

    pub fn set_document(&mut self, link: &Link, frame: &Frame) {
        // A frame that another process draws does not know what it is part of.
        let known = self.frames.get(&frame.id);
        let parent = known.and_then(|frame| frame.parent.clone());
        let state = FrameState {
            link: link.clone(),
            parent: frame.parent_id.clone().or(parent),
            document: frame.loader_id.clone(),
        };
        self.frames.insert(frame.id.clone(), state);
    }

    /// The number of an element for as long as its document lives. No other element ever gets it.
    pub fn number(&mut self, element: Element) -> u32 {
        if let Some(number) = self.numbers.get(&element) {
            return *number;
        }
        self.last_number += 1;
        self.elements.insert(self.last_number, element.clone());
        self.numbers.insert(element, self.last_number);
        self.last_number
    }

    /// The element with this number, or `None` if its document is gone.
    pub fn element(&self, number: u32) -> Option<Element> {
        let element = self.elements.get(&number)?;
        let frame = self.frames.get(&element.frame)?;
        let same = frame.document == element.document && frame.link == element.link;
        same.then(|| element.clone())
    }
}
