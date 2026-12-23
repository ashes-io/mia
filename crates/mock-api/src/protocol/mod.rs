//! What differs between the providers' protocols.

mod anthropic;
mod chat;
mod gemini;
mod responses;

use std::hash::{BuildHasher as _, Hasher as _, RandomState};

use serde_json::{Map, Value, json};

use crate::{
    HttpRequest, Request,
    reply::{Failure, Piece, Usage},
};

/// Reads the requests of one protocol and words the replies to them.
pub(crate) trait Protocol {
    fn read(&self, http: HttpRequest) -> Request;
    fn answer(&self, request: &Request, usage: Usage) -> Box<dyn Encoder>;
    fn error(&self, failure: &Failure) -> Value;
}

/// Words one answer. The caller passes on every piece, and sends either the events or the whole.
pub(crate) trait Encoder {
    /// The stream's first events.
    fn open(&mut self) -> String;
    fn piece(&mut self, piece: &Piece) -> String;
    /// The events that end the stream.
    fn close(&mut self) -> String;
    /// The document for a request that wants no stream.
    fn whole(&mut self) -> Value;
}

/// The protocol of a request that asks a model for an answer.
pub(crate) fn at(http: &HttpRequest) -> Option<&'static dyn Protocol> {
    if http.method != "POST" {
        return None;
    }
    let path = http.path.split('?').next()?;
    if path.ends_with("/messages") {
        Some(&anthropic::Messages)
    } else if path.ends_with("/responses") {
        Some(&responses::Responses)
    } else if path.ends_with("/chat/completions") {
        Some(&chat::ChatCompletions)
    } else if path.ends_with(":streamGenerateContent") || path.ends_with(":generateContent") {
        Some(&gemini::Gemini)
    } else {
        None
    }
}

/// Stands for the encrypted reasoning and signatures that clients hand back unread.
const OPAQUE: &str = "bW9jaw==";

fn event(data: &Value) -> String {
    format!("data: {data}\n\n")
}

/// An event that carries its type both beside and inside its data.
fn typed_event(data: Value) -> String {
    let name = data["type"].as_str().unwrap_or_default();
    format!("event: {name}\n") + &event(&data)
}

/// An id no other answer has, not even one of another server the same conversation meets.
fn id(prefix: &str) -> String {
    format!(
        "{prefix}_{:016x}",
        RandomState::new().build_hasher().finish()
    )
}

/// The text in a message's content, which is a string or a list of parts.
fn texts(content: &Value) -> Vec<String> {
    match content {
        Value::String(text) => vec![text.clone()],
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| Some(part["text"].as_str()?.to_owned()))
            .collect(),
        _ => Vec::new(),
    }
}

/// Arguments, which OpenAI's protocols carry as JSON inside a string.
fn parsed(arguments: &Value) -> Value {
    let parsed = arguments
        .as_str()
        .and_then(|json| serde_json::from_str(json).ok());
    parsed.unwrap_or_else(|| arguments.clone())
}

fn openai_error(failure: &Failure) -> Value {
    let (kind, code) = match failure.status {
        401 => ("invalid_request_error", "invalid_api_key"),
        429 => ("rate_limit_error", "rate_limit_exceeded"),
        400..500 => ("invalid_request_error", "invalid_request_error"),
        _ => ("server_error", "server_error"),
    };
    json!({"error": {"message": failure.message, "type": kind, "code": code, "param": null}})
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Everything the body sets besides `known` fields.
fn options(body: &Value, known: &[&str]) -> Map<String, Value> {
    let mut options = body.as_object().cloned().unwrap_or_default();
    options.retain(|name, _| !known.contains(&name.as_str()));
    options
}

/// Arguments arrive in several chunks, so that a client has to put them together.
fn halves(json: &str) -> [&str; 2] {
    json.split_at(json.floor_char_boundary(json.len() / 2))
        .into()
}

fn append(field: &mut Value, text: &str) {
    if let Value::String(field) = field {
        field.push_str(text);
    }
}
