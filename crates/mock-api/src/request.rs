use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

/// A request exactly as it arrived.
#[derive(Clone, Debug, Serialize)]
pub struct HttpRequest {
    pub method: String,
    /// The path with its query.
    pub path: String,
    /// Names are in lower case.
    pub headers: BTreeMap<String, String>,
    /// `null` when the body is empty or not JSON.
    pub body: Value,
}

/// A request for a model's answer, in terms common to all protocols.
#[derive(Clone, Debug, Serialize)]
pub struct Request {
    pub model: String,
    /// Whether the answer is to be streamed.
    pub stream: bool,
    /// Everything else the request sets, such as reasoning effort, by the protocol's own names.
    pub options: Map<String, Value>,
    pub messages: Vec<Message>,
    /// The tools on offer, by the names [`Answer::call`](crate::Answer::call) takes.
    pub tools: Vec<String>,
    pub http: HttpRequest,
}

impl Request {
    /// Whether anyone says these words in the conversation, the system and the tools included.
    pub fn mentions(&self, words: &str) -> bool {
        self.messages.iter().any(|message| match message {
            Message::System(text)
            | Message::User(text)
            | Message::Assistant(text)
            | Message::Result(text) => text.contains(words),
            Message::Call { .. } => false,
        })
    }
}

/// One part of the conversation. Parts without a common form, such as images and earlier reasoning,
/// are only in the raw body.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
    System(String),
    User(String),
    Assistant(String),
    Call {
        name: String,
        arguments: Value,
    },
    /// What a tool gave back.
    Result(String),
}

/// Anything the server was asked.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Received {
    /// A request that offers tools.
    Agent(Request),
    /// A request for an answer that offers no tools.
    Plain(Request),
    /// Anything that does not ask for an answer.
    Other(HttpRequest),
}
