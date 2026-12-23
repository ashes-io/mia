//! OpenAI Responses.

use serde_json::{Value, json};

use super::{Answer, Api, End, List, chat, join};
use crate::{Model, Prompt, Usage};

pub struct Responses;

impl Api for Responses {
    fn headers(&self, key: Option<&str>) -> Vec<(&'static str, String)> {
        chat::bearer(key)
    }

    fn path(&self, _: &str) -> String {
        "/responses".into()
    }

    fn request(&self, model: &Model, prompt: &Prompt) -> Value {
        // Without `store`, OpenAI keeps what it was sent for a month.
        let mut request = json!({"model": model.id, "input": prompt.input, "store": false});
        if !prompt.instructions.is_empty() {
            request["instructions"] = json!(prompt.instructions);
        }
        request
    }

    fn answer(&self, response: &Value) -> Option<Answer> {
        let messages = response["output"].as_array()?.iter();
        let messages = messages.filter(|item| item["type"] == "message");
        let parts: Value = messages
            .filter_map(|message| message["content"].as_array())
            .flatten()
            .cloned()
            .collect();
        let refusal = parts.as_array().into_iter().flatten();
        let refusal = refusal.filter_map(|part| part["refusal"].as_str()).next();
        let incomplete = response["incomplete_details"]["reason"].as_str();
        let failed = response["error"]["message"].as_str();
        let usage = &response["usage"];
        Some(Answer {
            text: join(&parts, |part| part["type"] == "output_text"),
            end: match incomplete.or(failed).or(refusal) {
                None => End::Done,
                Some("max_output_tokens") => End::OutputLimit,
                Some(other) => End::Other(other.into()),
            },
            usage: Usage {
                input: usage["input_tokens"].as_u64(),
                output: usage["output_tokens"].as_u64(),
            },
        })
    }

    fn list_path(&self, _: Option<&str>) -> String {
        chat::LIST.into()
    }

    fn list(&self, response: &Value) -> Option<List> {
        chat::list(response)
    }
}
