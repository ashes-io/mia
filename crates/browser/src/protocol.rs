//! The DevTools protocol: JSON messages through a pair of pipes, each ended by a zero byte.

use std::{
    io::{BufRead as _, BufReader, PipeReader, PipeWriter, Write as _},
    sync::{Mutex, mpsc},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{DialogKind, Menu, events::lock, run::spawn};

/// Names the part of the browser that a message is about, or the browser as a whole.
/// The protocol calls it a session.
pub type Link = Option<String>;

/// The address of an empty page.
pub const BLANK: &str = "about:blank";

pub enum Message {
    Reply {
        id: u64,
        result: Result<Value, String>,
    },
    Event(Link, Event),
}

/// The events that matter here, by the names the protocol gives them.
#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params", rename_all_fields = "camelCase")]
pub enum Event {
    #[serde(rename = "Target.attachedToTarget")]
    Attached {
        session_id: String,
        target_info: Target,
    },
    #[serde(rename = "Target.detachedFromTarget")]
    Detached { session_id: String },
    #[serde(rename = "Target.targetCrashed")]
    Crashed { target_id: String },
    #[serde(rename = "Browser.downloadWillBegin")]
    DownloadBegan {
        frame_id: String,
        guid: String,
        url: String,
        suggested_filename: String,
    },
    #[serde(rename = "Browser.downloadProgress")]
    DownloadProgress {
        guid: String,
        received_bytes: f64,
        state: Progress,
    },
    #[serde(rename = "Page.frameAttached")]
    FrameAttached {
        frame_id: String,
        parent_frame_id: String,
    },
    #[serde(rename = "Page.frameNavigated")]
    FrameNavigated { frame: Frame },
    #[serde(rename = "Page.navigatedWithinDocument")]
    MovedWithinDocument { frame_id: String, url: String },
    #[serde(rename = "Page.frameDetached")]
    FrameDetached { frame_id: String, reason: String },
    #[serde(rename = "Page.frameRequestedNavigation")]
    NavigationRequested {
        url: String,
        disposition: Disposition,
    },
    #[serde(rename = "Page.windowOpen")]
    WindowOpened { user_gesture: bool },
    #[serde(rename = "Page.frameStartedLoading")]
    LoadingStarted { frame_id: String },
    #[serde(rename = "Page.frameStoppedLoading")]
    LoadingStopped { frame_id: String },
    #[serde(rename = "Page.javascriptDialogOpening")]
    DialogOpened {
        r#type: DialogKind,
        message: String,
        #[serde(default)]
        default_prompt: String,
    },
    #[serde(rename = "Page.javascriptDialogClosed")]
    DialogClosed {},
    #[serde(rename = "Page.fileChooserOpened")]
    FilesWanted {
        mode: ChooserMode,
        backend_node_id: Option<i64>,
    },
    #[serde(rename = "Runtime.consoleAPICalled")]
    Console { r#type: String, args: Vec<Value> },
    /// The script that mia runs beside those of the page has something to tell.
    #[serde(rename = "Runtime.bindingCalled")]
    Told { payload: String },
    #[serde(rename = "Runtime.exceptionThrown")]
    Exception { exception_details: Value },
    #[serde(rename = "Network.requestWillBeSent")]
    RequestSent {
        request_id: String,
        request: Request,
    },
    #[serde(rename = "Network.responseReceived")]
    Response {
        request_id: String,
        r#type: String,
        #[serde(default)]
        frame_id: String,
        response: Response,
    },
    #[serde(rename = "Network.loadingFinished")]
    RequestFinished { request_id: String },
    #[serde(rename = "Network.loadingFailed")]
    RequestFailed {
        request_id: String,
        error_text: String,
    },
    /// The server wants a name and a password before it shows the document.
    #[serde(rename = "Fetch.authRequired")]
    PasswordWanted { request_id: String },
    #[serde(rename = "Fetch.requestPaused")]
    RequestPaused {
        request_id: String,
        frame_id: String,
        request: Request,
    },
}

/// What the script beside the page tells.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Told {
    LedOut(String),
    Menu(Menu),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub target_id: String,
    pub r#type: String,
    pub url: String,
    pub opener_id: Option<String>,
    /// The profile it belongs to.
    pub browser_context_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub id: String,
    pub parent_id: Option<String>,
    /// Names the document. Another one gets another name.
    pub loader_id: String,
    url: String,
    url_fragment: Option<String>,
    /// The address that could not be opened, if the document only says so.
    unreachable_url: Option<String>,
}

impl Frame {
    pub fn address(&self) -> String {
        match (&self.unreachable_url, &self.url_fragment) {
            (Some(address), _) => address.clone(),
            // The rest only told mia which page it is.
            _ if self.url == BLANK => BLANK.to_owned(),
            (None, fragment) => format!("{}{}", self.url, fragment.as_deref().unwrap_or_default()),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Request {
    pub url: String,
    pub method: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub status: i64,
    pub status_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Progress {
    #[serde(rename(deserialize = "inProgress"))]
    Running,
    Completed,
    Canceled,
}

/// Where a page wants to show an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Disposition {
    NewTab,
    NewWindow,
    #[serde(other)]
    Here,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChooserMode {
    SelectSingle,
    SelectMultiple,
}

/// Sends commands. A thread of its own writes them, so that nobody waits for a busy browser.
pub struct Writer(Mutex<Sending>);

struct Sending {
    messages: mpsc::Sender<Vec<u8>>,
    last_id: u64,
}

pub struct Reader(BufReader<PipeReader>);

impl Writer {
    pub fn new(mut pipe: PipeWriter) -> Self {
        let (messages, waiting) = mpsc::channel::<Vec<u8>>();
        spawn("browser commands", move || {
            // The pipe breaks when the browser ends, which its reader notices too.
            let _ = waiting
                .iter()
                .try_for_each(|message| pipe.write_all(&message));
        });
        Self(Mutex::new(Sending {
            messages,
            last_id: 0,
        }))
    }

    /// Sends a command and returns the number its reply will have. Commands are carried out in
    /// the order in which they are sent. `prepare` runs before anything can reply.
    pub fn send(&self, link: &Link, method: &str, params: Value, prepare: impl FnOnce(u64)) -> u64 {
        let mut sending = lock(&self.0);
        sending.last_id += 1;
        let id = sending.last_id;
        prepare(id);
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(link) = link {
            message["sessionId"] = link.as_str().into();
        }
        let mut message = message.to_string().into_bytes();
        message.push(0);
        // Fails once the browser has gone.
        let _ = sending.messages.send(message);
        id
    }
}

impl Reader {
    pub fn new(pipe: PipeReader) -> Self {
        Self(BufReader::with_capacity(1 << 16, pipe))
    }

    /// The next message that matters, or `None` once the browser has gone.
    pub fn next(&mut self) -> Option<Message> {
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            self.0.read_until(0, &mut bytes).ok()?;
            bytes.pop()?;
            if let Some(message) = parse(&bytes) {
                return Some(message);
            }
        }
    }
}

/// The command that answers a dialog. `text` is for a prompt.
pub fn dialog_answer(accept: bool, text: Option<String>) -> (&'static str, Value) {
    let mut params = json!({ "accept": accept });
    if let Some(text) = text {
        params["promptText"] = text.into();
    }
    ("Page.handleJavaScriptDialog", params)
}

fn parse(bytes: &[u8]) -> Option<Message> {
    #[derive(Deserialize)]
    struct Envelope {
        id: Option<u64>,
        result: Option<Value>,
        error: Option<Refusal>,
        #[serde(rename = "sessionId")]
        link: Link,
        method: Option<String>,
        params: Option<Value>,
    }

    #[derive(Deserialize)]
    struct Refusal {
        message: String,
    }

    let envelope: Envelope = serde_json::from_slice(bytes).ok()?;
    if let Some(id) = envelope.id {
        let result = match envelope.error {
            Some(refusal) => Err(refusal.message),
            None => Ok(envelope.result.unwrap_or_default()),
        };
        return Some(Message::Reply { id, result });
    }
    let event = json!({ "method": envelope.method?, "params": envelope.params? });
    let event = Event::deserialize(event).ok()?;
    Some(Message::Event(envelope.link, event))
}
