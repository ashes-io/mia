use std::{collections::BTreeMap, time::Duration};

use serde::Deserialize;
use serde_json::Value;

/// What the server does with one request.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Reply {
    Answer(Answer),
    Failure(Failure),
}

impl From<Answer> for Reply {
    fn from(answer: Answer) -> Self {
        Self::Answer(answer)
    }
}

impl From<Failure> for Reply {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}

/// What the model says, step by step. A request that asks for a stream gets each step as it comes;
/// any other gets everything at the end.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub(crate) steps: Vec<Step>,
    #[serde(default)]
    pub(crate) usage: Usage,
    #[serde(default)]
    pub(crate) cut: bool,
}

impl Answer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reasons, in one chunk.
    pub fn think(self, text: impl Into<String>) -> Self {
        self.step(Step::Say(Piece::Think(text.into())))
    }

    /// Writes one chunk of text.
    pub fn text(self, text: impl Into<String>) -> Self {
        self.step(Step::Say(Piece::Text(text.into())))
    }

    /// Calls a tool by the name the agent knows it by, however the protocol words the call.
    /// A tool that takes plain text instead of JSON gets its input as a JSON string.
    pub fn call(self, name: impl Into<String>, arguments: Value) -> Self {
        self.step(Step::Say(Piece::Call {
            name: name.into(),
            arguments,
        }))
    }

    /// Waits before the next step.
    pub fn pause(self, time: Duration) -> Self {
        self.step(Step::PauseMs(time.as_millis() as u64))
    }

    /// Waits until the test calls [`MockApi::release`](crate::MockApi::release) with this name.
    pub fn hold(self, name: impl Into<String>) -> Self {
        self.step(Step::Hold(name.into()))
    }

    /// Sends data that is not valid JSON.
    pub fn malformed(self) -> Self {
        self.step(Step::Malformed)
    }

    /// Drops the connection after the last step instead of ending the answer.
    pub fn cut(mut self) -> Self {
        self.cut = true;
        self
    }

    /// Reports these token counts instead of the default ones.
    pub fn usage(mut self, usage: Usage) -> Self {
        self.usage = usage;
        self
    }

    fn step(mut self, step: Step) -> Self {
        self.steps.push(step);
        self
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Step {
    PauseMs(u64),
    Hold(String),
    Malformed,
    #[serde(untagged)]
    Say(Piece),
}

/// A part of what the model says.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Piece {
    Think(String),
    Text(String),
    Call { name: String, arguments: Value },
}

/// Token counts of one answer. No token is counted twice; protocols that report sums get sums.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Usage {
    /// Read by the model, without what came from the cache.
    pub input: u64,
    pub cached: u64,
    /// Written by the model, without its reasoning.
    pub output: u64,
    pub reasoning: u64,
}

impl Usage {
    pub(crate) fn read(self) -> u64 {
        self.input + self.cached
    }

    pub(crate) fn written(self) -> u64 {
        self.output + self.reasoning
    }

    pub(crate) fn total(self) -> u64 {
        self.read() + self.written()
    }
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            input: 100,
            cached: 0,
            output: 20,
            reasoning: 5,
        }
    }
}

/// An HTTP error in the words of the protocol that was asked.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub(crate) status: u16,
    pub(crate) kind: Option<String>,
    pub(crate) message: String,
    #[serde(default)]
    pub(crate) headers: BTreeMap<String, String>,
}

impl Failure {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            kind: None,
            message: message.into(),
            headers: BTreeMap::new(),
        }
    }

    /// Says what kind of error this is, such as `usage_limit_reached`, where the protocol's usual one
    /// for the status does not do.
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// Adds a response header, such as `retry-after`.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(name.into(), value.into());
        self
    }
}
