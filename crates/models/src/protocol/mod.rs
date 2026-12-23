//! What differs between the protocols: where a request goes, how it is worded, and how to read
//! what comes back.

mod anthropic;
mod chat;
mod gemini;
mod responses;

use std::fmt::Display;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

use crate::{Model, ModelOption, Prompt, Protocol, Usage};

pub trait Api {
    /// The headers it needs besides the content type. Without a key it sends none.
    fn headers(&self, key: Option<&str>) -> Vec<(&'static str, String)>;
    /// Where to ask this model.
    fn path(&self, model: &str) -> String;
    fn request(&self, model: &Model, prompt: &Prompt) -> Value;
    /// `None` if this is not what the protocol prescribes.
    fn answer(&self, response: &Value) -> Option<Answer>;
    /// Where to get the list of models, or its next page.
    fn list_path(&self, page: Option<&str>) -> String;
    /// `None` if this is not what the protocol prescribes.
    fn list(&self, response: &Value) -> Option<List>;
}

pub struct Answer {
    pub text: String,
    pub end: End,
    pub usage: Usage,
}

/// Why the model stopped.
pub enum End {
    Done,
    OutputLimit,
    /// Something else, in the provider's words.
    Other(String),
}

pub struct List {
    pub models: Vec<Model>,
    /// What to ask for to get the next page.
    pub next: Option<String>,
}

pub fn api(protocol: Protocol) -> &'static dyn Api {
    match protocol {
        Protocol::AnthropicMessages => &anthropic::Messages,
        Protocol::OpenAiResponses => &responses::Responses,
        Protocol::OpenAiChat => &chat::ChatCompletions,
        Protocol::Gemini => &gemini::Gemini,
    }
}

/// What a provider says about a request it refuses. Compatible servers mix the forms of the
/// protocols they imitate, so all of them are read alike.
#[derive(Default)]
pub struct Refusal {
    pub message: String,
    /// The names it gives to the error.
    codes: Vec<String>,
    /// The fields of the request it objects to.
    pub fields: Vec<String>,
}

impl Refusal {
    pub fn read(body: &[u8]) -> Self {
        let Ok(json) = serde_json::from_slice::<Value>(body) else {
            return Self {
                message: String::from_utf8_lossy(body).trim().into(),
                ..Self::default()
            };
        };
        let error = &json["error"];
        let messages = [&error["message"], error, &json["message"], &json["detail"]];
        let message = messages.into_iter().find_map(Value::as_str);
        let details = || error["details"].as_array().into_iter().flatten();
        let violations = details().flat_map(|detail| detail["fieldViolations"].as_array());
        let codes = [&error["type"], &error["code"]].into_iter();
        let fields = violations.flatten().map(|violation| &violation["field"]);
        let strings = |values: Vec<&Value>| {
            let strings = values.into_iter().filter_map(Value::as_str);
            strings
                .filter(|text| !text.is_empty())
                .map(Into::into)
                .collect()
        };
        Self {
            message: message.map_or_else(|| json.to_string(), Into::into),
            codes: strings(
                codes
                    .chain(details().map(|detail| &detail["reason"]))
                    .collect(),
            ),
            fields: strings(fields.chain([&error["param"]]).collect()),
        }
    }

    pub fn is_about_the_key(&self) -> bool {
        self.has_code(&["invalid_api_key", "API_KEY_INVALID"])
    }

    pub fn is_about_the_model(&self) -> bool {
        self.has_code(&["model_not_found"]) || self.fields.iter().any(|field| field == "model")
    }

    fn has_code(&self, names: &[&str]) -> bool {
        self.codes.iter().any(|code| names.contains(&code.as_str()))
    }
}

/// Text as a part of an address, where some characters have a meaning of their own.
fn escape(text: &str) -> impl Display + '_ {
    const SPECIAL: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(text, SPECIAL)
}

/// The text of all parts that `wanted` accepts.
fn join(parts: &Value, wanted: impl Fn(&Value) -> bool) -> String {
    let parts = parts.as_array().into_iter().flatten();
    parts
        .filter(|part| wanted(part))
        .filter_map(|part| part["text"].as_str())
        .collect()
}

/// A number of tokens. Some servers write 0 for what they do not know.
fn tokens(value: &Value) -> Option<u64> {
    value.as_u64().filter(|tokens| *tokens > 0)
}

fn sum(parts: &[&Value]) -> Option<u64> {
    parts
        .iter()
        .filter_map(|part| part.as_u64())
        .reduce(|sum, part| sum + part)
}

/// The option for these levels of effort, if there are any.
fn effort(levels: Vec<&str>, describe: fn(Vec<&str>) -> ModelOption) -> Vec<ModelOption> {
    let known = Some(levels).filter(|levels| !levels.is_empty());
    known.map(describe).into_iter().collect()
}

fn name(value: &Value, id: &str) -> String {
    value.as_str().unwrap_or(id).into()
}
