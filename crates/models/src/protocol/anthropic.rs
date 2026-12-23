//! Anthropic Messages.

use serde_json::{Value, json};

use super::{Answer, Api, End, List, effort, escape, join, name, sum, tokens};
use crate::{Capabilities, Model, Prompt, Usage, presets};

/// This protocol insists on a limit, so there has to be one for models whose own is unknown. The
/// texts mia asks for are short, but thinking counts as well.
const OUTPUT_LIMIT: u64 = 16_000;

pub struct Messages;

impl Api for Messages {
    fn headers(&self, key: Option<&str>) -> Vec<(&'static str, String)> {
        // Compatible servers know this version best, and Anthropic keeps it as it is.
        let version = ("anthropic-version", "2023-06-01".into());
        let key = key.map(|key| ("x-api-key", key.into()));
        [version].into_iter().chain(key).collect()
    }

    fn path(&self, _: &str) -> String {
        "/v1/messages".into()
    }

    fn request(&self, model: &Model, prompt: &Prompt) -> Value {
        let limit = model.output_limit.unwrap_or(OUTPUT_LIMIT);
        let mut request = json!({
            "model": model.id, "max_tokens": limit,
            "messages": [{"role": "user", "content": prompt.input}],
        });
        if !prompt.instructions.is_empty() {
            request["system"] = json!(prompt.instructions);
        }
        request
    }

    fn answer(&self, response: &Value) -> Option<Answer> {
        let usage = &response["usage"];
        response["content"].as_array()?;
        Some(Answer {
            text: join(&response["content"], |block| block["type"] == "text"),
            end: match response["stop_reason"].as_str() {
                None | Some("end_turn" | "stop_sequence") => End::Done,
                Some("max_tokens" | "model_context_window_exceeded") => End::OutputLimit,
                Some(other) => End::Other(other.into()),
            },
            usage: Usage {
                input: sum(&[
                    &usage["input_tokens"],
                    &usage["cache_creation_input_tokens"],
                    &usage["cache_read_input_tokens"],
                ]),
                output: usage["output_tokens"].as_u64(),
            },
        })
    }

    fn list_path(&self, page: Option<&str>) -> String {
        let after = page
            .map(|id| format!("&after_id={}", escape(id)))
            .unwrap_or_default();
        format!("/v1/models?limit=1000{after}")
    }

    fn list(&self, response: &Value) -> Option<List> {
        let models = response["data"].as_array()?.iter().filter_map(model);
        let more = response["has_more"] == true;
        let last = response["last_id"].as_str().filter(|_| more);
        Some(List {
            models: models.collect(),
            next: last.map(Into::into),
        })
    }
}

fn model(entry: &Value) -> Option<Model> {
    let id = entry["id"].as_str()?;
    let able = &entry["capabilities"];
    let levels = able["effort"].as_object().into_iter().flatten();
    let levels = levels.filter(|(_, level)| level["supported"] == true);
    let levels = levels.map(|(name, _)| name.as_str()).collect();
    Some(Model {
        name: name(&entry["display_name"], id),
        context_window: tokens(&entry["max_input_tokens"]),
        output_limit: tokens(&entry["max_tokens"]),
        capabilities: Capabilities {
            images: able["image_input"]["supported"].as_bool(),
            tools: None,
            reasoning: able["thinking"]["supported"].as_bool(),
        },
        options: effort(levels, presets::anthropic_effort),
        ..Model::new(id)
    })
}
