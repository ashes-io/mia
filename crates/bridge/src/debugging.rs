//! How somebody who works on mia looks into one that runs. They get the tools that agents have
//! for the browser, and with these mia's own window is a page like any other.

#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(unix)]
use rustix::net::sockopt::socket_peercred;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    PageCall, PageNumber, Responder, ToolResult,
    listener::Listener,
    mcp, tools,
    wire::{Lines, Sender, Stream},
};

/// What is asked of a mia that is debugged.
#[derive(Clone, Debug, PartialEq)]
pub enum DebugCall {
    /// One of the tools for the browser.
    Page(PageCall<Surface>),
    /// One of the other tools for mia's window.
    Window(WindowCall),
    /// One of the tools that need no window.
    Mia(MiaCall),
}

/// `mia` for mia's own window, or the number of a page, from `browser_tabs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Surface {
    Window(Window),
    Page(PageNumber),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Window {
    Mia,
}

/// What mia's window does. As in [`PageCall`], there is one variant for each tool, and the comments
/// are what the model reads.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum WindowCall {
    /// Use the mouse in mia's window for what `browser_click` cannot do: point at something,
    /// click at a place, use another button, click twice, or drag.
    MiaMouse {
        /// Where to do it.
        at: Spot,
        /// Where to let go, if this is to drag.
        #[serde(default)]
        #[schemars(with = "Spot")]
        to: Option<Spot>,
        /// `left` if you do not say. With `none` the mouse only points.
        #[serde(default)]
        button: Button,
        /// How often to click. 1 if you do not say.
        #[serde(default)]
        #[schemars(with = "u32")]
        clicks: Option<u32>,
    },

    /// Give mia's window another size.
    MiaResize {
        /// In the pixels of its pictures.
        width: u32,
        height: u32,
    },

    /// Measure how long mia's window takes to draw all that it shows now, in milliseconds. It is
    /// drawn 20 times for that. A user sees a jerk from about 16 on, but mind that a debug build is
    /// several times slower than what they have.
    MiaFrames {},
}

/// What mia does without its window. As in [`PageCall`], there is one variant for each tool, and the
/// comments are what the model reads.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum MiaCall {
    /// See what mia knows, as JSON: its projects, bots, sessions, items, chains, messages,
    /// automations, missions and the proposals for them, each under its id, and its settings. Where
    /// something is left out it says how much that is; ask for that part alone.
    MiaState {
        /// The way to a part, such as `/sessions` or `/sessions/ID/state`. All of it if you do
        /// not say.
        #[serde(default)]
        #[schemars(with = "String")]
        at: Option<String>,
        /// About how many characters you want at most. 4000 if you do not say.
        #[serde(default)]
        #[schemars(with = "u32")]
        limit: Option<usize>,
    },

    /// Read what was said and done in a session, with the newest entry last, and what goes on in
    /// it now.
    MiaTranscript {
        /// Its id, from `mia_state`.
        session: String,
        /// For older entries: `earlier` from the last answer.
        #[serde(default)]
        #[schemars(with = "i64")]
        before: Option<i64>,
        /// How many entries. 20 if you do not say.
        #[serde(default)]
        #[schemars(with = "u32")]
        entries: Option<u32>,
        /// About how many characters you want at most. 4000 if you do not say.
        #[serde(default)]
        #[schemars(with = "u32")]
        limit: Option<usize>,
    },

    /// Wait until something is so in what mia knows, such as `present`: `"Idle"` at
    /// `/sessions/ID/state`.
    MiaWait {
        /// The way to the part that is meant, as in `mia_state`.
        at: String,
        /// Until the JSON of that part contains this. Give either this or `absent`.
        #[serde(default)]
        #[schemars(with = "String")]
        present: Option<String>,
        /// Until it does not contain this.
        #[serde(default)]
        #[schemars(with = "String")]
        absent: Option<String>,
        /// How long to wait at most: up to 50, and 10 if you do not say.
        #[serde(default)]
        #[schemars(with = "u32")]
        seconds: Option<u64>,
    },

    /// See what has changed lately in what mia knows, and what its service has complained about.
    MiaLog {
        /// The number of the last change that you know. Without it you get the newest ones.
        #[serde(default)]
        #[schemars(with = "u64")]
        after: Option<u64>,
        /// About how many characters you want at most. 4000 if you do not say.
        #[serde(default)]
        #[schemars(with = "u32")]
        limit: Option<usize>,
    },

    /// Read what mia and the program of an agent have said to each other lately, as it went over
    /// the wire. On a terminal that is what the agent's hooks have told, unless mia talks to the
    /// agent there too.
    MiaProtocol {
        /// The id of the session, from `mia_state`.
        session: String,
        /// The number of the last message that you know. Without it you get the newest ones.
        #[serde(default)]
        #[schemars(with = "u64")]
        after: Option<u64>,
        /// About how many characters you want at most. 4000 if you do not say. No message gets
        /// more than a quarter of that.
        #[serde(default)]
        #[schemars(with = "u32")]
        limit: Option<usize>,
    },

    /// Have mia do something that its window could ask for, also what no window shows yet.
    MiaCommand {
        /// A `Command` of mia's code as JSON, such as `{"Session": {"Interrupt": "ID"}}`. If it is
        /// wrong, nothing is done, and you are told what was expected there.
        command: serde_json::Map<String, Value>,
    },
}

/// The number of an element in the last snapshot, or a place in the picture of the whole window.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Spot {
    Element(u32),
    Place { x: f32, y: f32 },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Left,
    Right,
    Middle,
    None,
}

/// Of those for the browser, only what there is a use for.
const PAGE_TOOLS: [&str; 8] = [
    "browser_tabs",
    "browser_snapshot",
    "browser_click",
    "browser_fill",
    "browser_press",
    "browser_scroll",
    "browser_wait",
    "browser_screenshot",
];

const INSTRUCTIONS: &str = "Mia is a desktop program in which a user works with coding agents. \
    These tools show and operate one that was started with `mia --debug`, for whoever works on \
    Mia itself. Its window is the page `mia`: look at it with `browser_snapshot` and \
    `browser_screenshot`, and use it with the numbers of its elements. In `browser_wait` for \
    the window, `present` and `absent` take a part of a line of its snapshot, such as \
    `button \"Stop\"`, and `loaded` waits until nothing in it changes any more. A picture of the \
    whole window has one pixel for each of the window's. Places for `mia_mouse` are counted in \
    these, and so is `box` in a snapshot: left, top, width and height. What Mia knows is in \
    `mia_state`, also what no window shows, and `mia_transcript` has what was said in a session. \
    If something goes wrong, `mia_log` and `mia_protocol` have what led to it. \
    What you do is done: a message that you send reaches a real agent.";

/// The name of the socket in the folder of a mia that is debugged.
const SOCKET: &str = "debug.sock";

/// How long either side may take to say who it is.
const LIMIT: Duration = Duration::from_secs(2);

/// More than any tool takes. A mia that is silent for longer hangs.
const PATIENCE: Duration = Duration::from_secs(58);

/// Lets the user's programs look into this mia, except for those that it has started itself.
/// Dropping it ends that.
pub struct Debugging {
    _listener: Listener,
}

/// The first line of every connection, sent by mia: the folder with its data, or why it does not
/// serve this program.
type Greeting = Result<String, String>;

/// The only line that the other side sends: which tool is to do what.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DebugQuestion {
    tool: String,
    arguments: Value,
}

impl DebugQuestion {
    /// What is wanted. Otherwise this is advice for whoever asks.
    pub fn read(self) -> Result<DebugCall, String> {
        let Self { tool, arguments } = self;
        let definition = definitions().iter().find(|it| it["name"] == tool);
        if TOOLS_THERE_ARE.window.iter().any(|name| name == &tool) {
            tools::read(&tool, arguments, definition).map(DebugCall::Window)
        } else if tool.starts_with("browser_") {
            tools::read(&tool, arguments, definition).map(DebugCall::Page)
        } else {
            tools::read(&tool, arguments, definition).map(DebugCall::Mia)
        }
    }
}

#[cfg(windows)]
#[derive(Serialize, Deserialize)]
struct DebugHello {
    secret: String,
    pid: u32,
}

impl Debugging {
    /// Listens in `folder`, which is created if needed and closed to other users. `data` is what
    /// tells this mia apart from others.
    ///
    /// `mia` is called on many threads and must not block.
    #[cfg(unix)]
    pub fn open(
        folder: &Path,
        data: &Path,
        mia: impl Fn(DebugQuestion, Responder<ToolResult>) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let data = data.display().to_string();
        let listener = Listener::open(folder, SOCKET, move |stream| {
            answer(&stream, &data, &mia);
        })?;
        Ok(Self {
            _listener: listener,
        })
    }

    /// Listens in `folder`, recording an ephemeral loopback port and secret in `debug.sock`.
    #[cfg(windows)]
    pub fn open(
        folder: &Path,
        data: &Path,
        mia: impl Fn(DebugQuestion, Responder<ToolResult>) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let data = data.display().to_string();
        let secret = uuid::Uuid::new_v4().simple().to_string();
        let expected = secret.clone();
        let listener = Listener::open_with_secret(folder, SOCKET, &secret, move |stream| {
            answer(&stream, &data, &expected, &mia);
        })?;
        Ok(Self {
            _listener: listener,
        })
    }

    /// Whether the mia that runs in `folder` lets others look into it.
    #[cfg(unix)]
    pub fn is_open(folder: &Path) -> bool {
        UnixStream::connect(folder.join(SOCKET)).is_ok()
    }

    /// Whether the mia that runs in `folder` lets others look into it.
    #[cfg(windows)]
    pub fn is_open(folder: &Path) -> bool {
        crate::listener::is_open(&folder.join(SOCKET))
    }
}

#[cfg(unix)]
fn answer(
    stream: &UnixStream,
    data: &str,
    mia: impl Fn(DebugQuestion, Responder<ToolResult>),
) -> Option<()> {
    stream.set_read_timeout(Some(LIMIT)).ok()?;
    stream.set_write_timeout(Some(LIMIT)).ok()?;
    let sender = Sender::new(stream.try_clone().ok()?);
    let mut lines = Lines::new(stream.try_clone().ok()?);
    let greeting: Greeting = match is_mine(stream) {
        Some(false) => Ok(data.into()),
        // Such as an agent, which could answer its own questions in the window.
        _ => Err("Mia lets no program look into it that it has started itself".into()),
    };
    sender.send(&greeting);
    greeting.ok()?;
    let question = lines.receive()?;
    stream.set_read_timeout(None).ok()?;
    let answer = Responder::new(move |result: Option<ToolResult>| {
        sender.send(&result.unwrap_or_else(|| ToolResult::error("Mia could not do this")))
    });
    mia(question, answer);
    // The connection is needed until the answer has gone out, and the other side then ends it.
    while lines.next().is_some() {}
    Some(())
}

#[cfg(windows)]
fn answer(
    stream: &Stream,
    data: &str,
    expected_secret: &str,
    mia: impl Fn(DebugQuestion, Responder<ToolResult>),
) -> Option<()> {
    stream.set_read_timeout(Some(LIMIT)).ok()?;
    stream.set_write_timeout(Some(LIMIT)).ok()?;
    let sender = Sender::new(stream.try_clone().ok()?);
    let mut lines = Lines::new(stream.try_clone().ok()?);
    let hello: DebugHello = lines.receive()?;
    if !same_secret(&hello.secret, expected_secret) {
        return None;
    }
    let greeting: Greeting = if hello.pid == process::id() {
        Err("Mia lets no program look into it that it has started itself".into())
    } else {
        Ok(data.into())
    };
    sender.send(&greeting);
    greeting.ok()?;
    let question = lines.receive()?;
    stream.set_read_timeout(None).ok()?;
    let answer = Responder::new(move |result: Option<ToolResult>| {
        sender.send(&result.unwrap_or_else(|| ToolResult::error("Mia could not do this")))
    });
    mia(question, answer);
    while lines.next().is_some() {}
    Some(())
}

#[cfg(windows)]
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// Whether the program at the other end descends from this one. `None` if nobody can say.
#[cfg(unix)]
fn is_mine(stream: &UnixStream) -> Option<bool> {
    let mut id = socket_peercred(stream).ok()?.pid.as_raw_nonzero().get();
    while id > 1 {
        if id.unsigned_abs() == process::id() {
            return Some(true);
        }
        let stat = fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
        // The name before the last parenthesis may hold anything.
        let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
        id = fields.nth(1)?.parse().ok()?;
    }
    Some(false)
}

struct DebugTools {
    all: Vec<Value>,
    window: Vec<String>,
}

static TOOLS_THERE_ARE: LazyLock<DebugTools> = LazyLock::new(|| {
    let mut all = tools::describe::<PageCall<Surface>>();
    all.retain(|tool| PAGE_TOOLS.iter().any(|name| tool["name"] == *name));
    let window_tools = tools::describe::<WindowCall>();
    let window = window_tools
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect();
    all.extend(window_tools);
    all.extend(tools::describe::<MiaCall>());
    DebugTools { all, window }
});

fn definitions() -> &'static [Value] {
    &TOOLS_THERE_ARE.all
}

/// An MCP server for whoever debugs mia. It looks for the mia anew with each call, so that this
/// can end and start again.
pub struct Debugger<F> {
    /// The folders in which a mia may listen.
    folders: Arc<F>,
    calls: Mutex<Vec<JoinHandle<()>>>,
}

impl<F> Debugger<F> {
    pub fn new(folders: F) -> Self {
        Self {
            folders: Arc::new(folders),
            calls: Mutex::default(),
        }
    }

    /// Returns once every call has its answer. So a shell can write a line and close the pipe.
    pub fn finish(self) {
        let calls = self.calls.into_inner();
        for call in calls.unwrap_or_else(PoisonError::into_inner) {
            let _ = call.join();
        }
    }
}

impl<F: Fn() -> Vec<PathBuf> + Send + Sync + 'static> mcp::Server for Debugger<F> {
    fn instructions(&self) -> Option<&str> {
        Some(INSTRUCTIONS)
    }

    fn tools(&self) -> Option<Vec<&'static Value>> {
        Some(definitions().iter().collect())
    }

    fn call(&self, tool: &str, arguments: Value, answer: Responder<ToolResult>) {
        let folders = self.folders.clone();
        let question = DebugQuestion {
            tool: tool.into(),
            arguments,
        };
        let call = thread::spawn(move || {
            let result = ask(&folders(), &question);
            let _ = answer.send(result.unwrap_or_else(ToolResult::error));
        });
        let mut calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.retain(|call| !call.is_finished());
        calls.push(call);
    }
}

/// Asks the mia that listens in one of the folders.
fn ask(folders: &[PathBuf], question: &DebugQuestion) -> Result<ToolResult, String> {
    let mut found = Vec::new();
    let mut refusal = None;
    for mia in folders.iter().filter_map(|folder| Mia::reach(folder)) {
        match mia {
            Ok(mia) => found.push(mia),
            Err(words) => refusal = Some(words),
        }
    }
    match found.len() {
        0 => Err(refusal.unwrap_or_else(|| {
            "No Mia that can be debugged is running. Start one with `mia --debug --data FOLDER`, \
             where FOLDER is a new one for its data"
                .into()
        })),
        1 => found.remove(0).ask(question),
        _ => {
            let folders: Vec<_> = found.into_iter().map(|mia| mia.data).collect();
            Err(format!(
                "Several are running. Start this server as `mia mcp --data FOLDER` with one of \
                 these folders: {}",
                folders.join(", ")
            ))
        }
    }
}

/// A mia that can be debugged, as another program sees it.
struct Mia {
    stream: Stream,
    lines: Lines,
    /// The folder with its data.
    data: String,
}

impl Mia {
    /// The one that listens in this folder, if there is one, or why it does not serve this
    /// program.
    #[cfg(unix)]
    fn reach(folder: &Path) -> Option<Result<Self, String>> {
        let stream = UnixStream::connect(folder.join(SOCKET)).ok()?;
        stream.set_read_timeout(Some(LIMIT)).ok()?;
        stream.set_write_timeout(Some(LIMIT)).ok()?;
        let mut lines = Lines::new(stream.try_clone().ok()?);
        let greeting: Greeting = lines.receive()?;
        Some(greeting.map(|data| Self {
            stream,
            lines,
            data,
        }))
    }

    /// The one that listens in this folder, if there is one, or why it does not serve this
    /// program.
    #[cfg(windows)]
    fn reach(folder: &Path) -> Option<Result<Self, String>> {
        const CONNECT: Duration = Duration::from_millis(200);
        let recorded = fs::read_to_string(folder.join(SOCKET)).ok()?;
        let mut parts = recorded.split_whitespace();
        let address: std::net::SocketAddr = parts.next()?.parse().ok()?;
        let secret = parts.next()?.to_owned();
        let stream = std::net::TcpStream::connect_timeout(&address, CONNECT).ok()?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(LIMIT)).ok()?;
        stream.set_write_timeout(Some(LIMIT)).ok()?;
        Sender::new(stream.try_clone().ok()?).send(&DebugHello {
            secret,
            pid: process::id(),
        });
        let mut lines = Lines::new(stream.try_clone().ok()?);
        let greeting: Greeting = lines.receive()?;
        Some(greeting.map(|data| Self {
            stream,
            lines,
            data,
        }))
    }

    fn ask(mut self, question: &DebugQuestion) -> Result<ToolResult, String> {
        let _ = self.stream.set_read_timeout(Some(PATIENCE));
        let asked = Instant::now();
        Sender::new(self.stream).send(question);
        self.lines.receive().ok_or_else(|| {
            if asked.elapsed() < PATIENCE {
                "Mia has ended before it could answer. See what it wrote to its standard error, \
                 and start it again to go on"
            } else {
                "Mia runs but does not answer: its window hangs. Ending its process is the only \
                 way out"
            }
            .into()
        })
    }
}
