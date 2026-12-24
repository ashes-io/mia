use std::collections::BTreeMap;

use base64::prelude::{BASE64_STANDARD, Engine as _};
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

    /// The files of all pictures in the conversation, in whichever form the protocol has them.
    pub fn pictures(&self) -> Vec<Vec<u8>> {
        let mut pictures = Vec::new();
        collect_pictures(&self.http.body, &mut pictures);
        pictures
    }
}

fn collect_pictures(part: &Value, pictures: &mut Vec<Vec<u8>>) {
    match part {
        Value::Array(parts) => parts.iter().for_each(|it| collect_pictures(it, pictures)),
        Value::Object(fields) => {
            // Each protocol has a place of its own: Messages, Responses, Chat Completions, Gemini.
            let places = [
                &part["source"]["data"],
                &part["image_url"],
                &part["image_url"]["url"],
                &part["inlineData"]["data"],
            ];
            let content = places.into_iter().find_map(Value::as_str).map(|content| {
                let (_, content) = content.split_once(";base64,").unwrap_or(("", content));
                BASE64_STANDARD.decode(content)
            });
            match content {
                Some(Ok(picture)) => pictures.push(picture),
                _ => fields
                    .values()
                    .for_each(|it| collect_pictures(it, pictures)),
            }
        }
        _ => {}
    }
}

/// One part of the conversation. Parts without a common form, such as earlier reasoning, are only
/// in the raw body, and images are in [`Request::pictures`].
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
