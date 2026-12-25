//! Tells whoever debugs mia what it knows, and does for them what its window could ask for. None of
//! this needs a window.

mod knowledge;
mod log;

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use mia_agents::Overheard;
use mia_bridge::{MiaCall, ToolResult};
use mia_domain::{Command, SessionId, Workbench};
use mia_engine::{Engine, Position};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use knowledge::{all, length, part, shorten};
use log::Log;

/// How many characters an answer has at most, more or less, unless they want another number.
const ROOM: usize = 4000;

/// How many entries of a transcript they get, unless they want another number.
const ENTRIES: u32 = 20;

/// How often to look whether something has come about.
const MOMENT: Duration = Duration::from_millis(100);

/// Why something was not done, in words for an agent.
type Refusal = String;

/// Sees what the service sees, and answers whoever debugs mia.
#[derive(Clone)]
pub struct Witness {
    log: Arc<Mutex<Log>>,
    /// The file with what the service has complained about.
    complaints: PathBuf,
}

impl Witness {
    pub fn new(complaints: PathBuf) -> Self {
        Self {
            log: Arc::default(),
            complaints,
        }
    }

    /// Takes note of what mia knows now.
    pub fn sees(&self, workbench: &Workbench) {
        self.log().note(workbench, Timestamp::now());
    }

    /// Does what one of the tools is asked for. This takes as long as that takes.
    pub fn answer(&self, call: MiaCall, engine: &Engine) -> ToolResult {
        match self.try_to_answer(call, engine) {
            Ok(answer) => ToolResult::ok(answer.to_string()),
            Err(refusal) => ToolResult::error(refusal),
        }
    }

    fn try_to_answer(&self, call: MiaCall, engine: &Engine) -> Result<Value, Refusal> {
        match call {
            MiaCall::MiaState { at, limit } => {
                let state = state(engine, at.as_deref())?;
                Ok(shorten(&state, limit.unwrap_or(ROOM)))
            }
            MiaCall::MiaTranscript {
                session,
                before,
                entries,
                limit,
            } => {
                let said = transcript(engine, session, before, entries.unwrap_or(ENTRIES))?;
                Ok(shorten(&said, limit.unwrap_or(ROOM)))
            }
            MiaCall::MiaWait {
                at,
                present,
                absent,
                seconds,
            } => wait(engine, &at, present, absent, seconds.unwrap_or(10)),
            MiaCall::MiaLog { after, limit } => {
                let changes = self.log().since(after.unwrap_or(0));
                let mut log = fitting(changes, after, limit.unwrap_or(ROOM));
                let complaints = fs::read(&self.complaints).unwrap_or_default();
                let start = complaints.len().saturating_sub(ROOM);
                log["complaints"] = String::from_utf8_lossy(&complaints[start..]).into();
                Ok(log)
            }
            MiaCall::MiaProtocol {
                session,
                after,
                limit,
            } => {
                let said = engine.overheard(read(session.into())?, after.unwrap_or(0));
                let said = said.wait().map_err(|refused| refused.to_string())?;
                let said = said.iter().map(as_message).collect();
                Ok(fitting(said, after, limit.unwrap_or(ROOM)))
            }
            MiaCall::MiaCommand { command: wanted } => command(engine, wanted.into()),
        }
    }

    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What mia knows at this moment, or the part of it that `at` leads to.
fn state(engine: &Engine, at: Option<&str>) -> Result<Value, Refusal> {
    let known = engine.workbench().next_blocking();
    let known = all(&*known.ok_or("Mia is about to end")?);
    part(&known, at.unwrap_or_default()).cloned()
}

fn transcript(
    engine: &Engine,
    session: String,
    before: Option<i64>,
    entries: u32,
) -> Result<Value, Refusal> {
    let session: SessionId = read(session.into())?;
    let before: Position = read(before.unwrap_or(i64::MAX).into())?;
    let page = engine.earlier(session, before, entries).wait();
    let page = page.map_err(|refused| refused.to_string())?;
    let now = engine.session(session).next_blocking().unwrap_or_default();
    Ok(json!({"entries": page.events, "earlier": page.earlier, "now": now.live}))
}

/// Waits until a part of what mia knows has some words in its JSON, or no longer has them.
fn wait(
    engine: &Engine,
    at: &str,
    present: Option<String>,
    absent: Option<String>,
    seconds: u64,
) -> Result<Value, Refusal> {
    let (words, wanted) = match (present, absent) {
        (Some(words), None) => (words, true),
        (None, Some(words)) => (words, false),
        _ => return Err("give either `present` or `absent`".into()),
    };
    // Clients give up on a tool after a minute.
    let seconds = seconds.min(50);
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        // What is not there yet, or no longer, has no words.
        let state = state(engine, Some(at));
        let has = state
            .as_ref()
            .is_ok_and(|it| it.to_string().contains(&words));
        if has == wanted {
            return Ok(shorten(&state.unwrap_or_default(), ROOM));
        }
        if Instant::now() > end {
            let state = shorten(&state?, ROOM);
            return Err(format!(
                "this did not come about in {seconds} seconds. Now it is {state}"
            ));
        }
        thread::sleep(MOMENT);
    }
}

fn command(engine: &Engine, command: Value) -> Result<Value, Refusal> {
    let command: Command = read(command).map_err(|refusal| {
        format!("{refusal}. All commands and what they hold are in crates/domain/src/command.rs")
    })?;
    let done = engine.send(command).wait();
    done.map_err(|refused| format!("Mia did not do it: {refused}"))?;
    Ok(json!({"done": true}))
}

/// As many of the entries as there is room for: the next ones after an entry that is known already,
/// or else the last ones.
fn fitting(entries: Vec<impl Serialize>, after: Option<u64>, room: usize) -> Value {
    let count = entries.len();
    let mut entries: Vec<Value> = entries
        .iter()
        .map(|entry| shorten(&json!(entry), room / 4))
        .collect();
    if after.is_none() {
        entries.reverse();
    }
    let mut left = room;
    entries.retain(|entry| {
        let length = length(entry);
        // Once one does not fit, none after it is told either.
        left = left.saturating_sub(length);
        left > 0
    });
    if after.is_none() {
        entries.reverse();
    }
    json!({"left_out": count - entries.len(), "entries": entries})
}

/// With what was said as JSON rather than as a text that holds JSON.
fn as_message(overheard: &Overheard) -> Value {
    let mut message = json!(overheard);
    if let Ok(said) = serde_json::from_str(&overheard.text) {
        message["text"] = said;
    }
    message
}

fn read<T: DeserializeOwned>(value: Value) -> Result<T, Refusal> {
    serde_json::from_value(value).map_err(|error| format!("Nothing was done: {error}"))
}
