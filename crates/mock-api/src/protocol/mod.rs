//! What differs between the providers' protocols.

mod anthropic;
mod chat;
mod gemini;
mod responses;

use std::hash::{BuildHasher as _, Hasher as _, RandomState};

use serde_json::{Map, Value, json};

use crate::{
    HttpRequest, Model, Request,
    reply::{Failure, Piece, Usage},
};

/// Reads the requests of one protocol and words the replies to them.
pub(crate) trait Protocol {
    fn read(&self, http: HttpRequest) -> Request;
    fn answer(&self, request: &Request, usage: Usage) -> Box<dyn Encoder>;
    fn error(&self, failure: &Failure) -> Value;
    /// The page of the model list that the query asks for.
    fn list(&self, models: &[Model], query: &str) -> Value;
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

/// The protocol of a request for the list of models. Anthropic and OpenAI have the same path for it,
/// and only Anthropic wants to know the version.
pub(crate) fn of_list(http: &HttpRequest) -> Option<&'static dyn Protocol> {
    let path = http.path.split('?').next()?;
    if http.method != "GET" || !path.ends_with("/models") {
        None
    } else if path.ends_with("/v1beta/models") {
        Some(&gemini::Gemini)
    } else if http.headers.contains_key("anthropic-version") {
        Some(&anthropic::Messages)
    } else {
        Some(&chat::ChatCompletions)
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
    let kind = failure.kind.as_deref().unwrap_or(kind);
    json!({"error": {"message": failure.message, "type": kind, "code": code, "param": null}})
}

/// The list of OpenAI, which only names the models, with the fields OpenRouter adds to it.
fn openai_list(models: &[Model]) -> Value {
    let describe = |model: &Model| {
        let mut entry =
            json!({"id": model.id, "object": "model", "created": 0, "owned_by": "mock"});
        if let Some(name) = &model.name {
            entry["name"] = json!(name);
        }
        if let Some(tokens) = model.context {
            entry["context_length"] = json!(tokens);
        }
        if let Some(tokens) = model.output {
            entry["top_provider"] = json!({"max_completion_tokens": tokens});
        }
        if let Some(images) = model.images {
            let kinds: &[&str] = if images {
                &["text", "image"]
            } else {
                &["text"]
            };
            entry["architecture"] = json!({"input_modalities": kinds});
        }
        if let Some(levels) = &model.efforts {
            entry["reasoning"] = json!({"supported_efforts": levels});
        }
        entry
    };
    json!({"object": "list", "data": models.iter().map(describe).collect::<Vec<_>>()})
}

/// A parameter of a query, as it is written there.
fn parameter<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
    Some(pairs.find(|(key, _)| *key == name)?.1)
}

/// The models from `start` on that fit on a page, and whether more follow.
fn page<'a>(
    models: &'a [Model],
    start: usize,
    size: Option<&str>,
    usual: usize,
) -> (&'a [Model], bool) {
    let size = size.and_then(|size| size.parse().ok()).unwrap_or(usual);
    let rest = models.get(start..).unwrap_or_default();
    let page = &rest[..rest.len().min(size).min(1000)];
    (page, page.len() < rest.len())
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
