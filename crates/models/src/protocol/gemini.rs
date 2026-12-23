//! Gemini.

use serde_json::{Value, json};

use super::{Answer, Api, End, List, escape, join, name, sum, tokens};
use crate::{Capabilities, Model, Prompt, Usage};

pub struct Gemini;

impl Api for Gemini {
    fn headers(&self, key: Option<&str>) -> Vec<(&'static str, String)> {
        let key = key.map(|key| ("x-goog-api-key", key.into()));
        key.into_iter().collect()
    }

    fn path(&self, model: &str) -> String {
        format!("/v1beta/models/{}:generateContent", escape(model))
    }

    fn request(&self, _: &Model, prompt: &Prompt) -> Value {
        let mut request =
            json!({"contents": [{"role": "user", "parts": [{"text": prompt.input}]}]});
        if !prompt.instructions.is_empty() {
            request["systemInstruction"] = json!({"parts": [{"text": prompt.instructions}]});
        }
        request
    }

    fn answer(&self, response: &Value) -> Option<Answer> {
        let usage = &response["usageMetadata"];
        let usage = Usage {
            input: usage["promptTokenCount"].as_u64(),
            output: sum(&[&usage["candidatesTokenCount"], &usage["thoughtsTokenCount"]]),
        };
        if let Some(reason) = response["promptFeedback"]["blockReason"].as_str() {
            return Some(Answer {
                text: String::new(),
                end: End::Other(reason.into()),
                usage,
            });
        }
        let candidate = response["candidates"].as_array()?.first()?;
        Some(Answer {
            text: join(&candidate["content"]["parts"], |part| {
                part["thought"] != true
            }),
            end: match candidate["finishReason"].as_str() {
                None | Some("STOP") => End::Done,
                Some("MAX_TOKENS") => End::OutputLimit,
                Some(other) => End::Other(other.into()),
            },
            usage,
        })
    }

    fn list_path(&self, page: Option<&str>) -> String {
        let token = page.map(|token| format!("&pageToken={}", escape(token)));
        format!("/v1beta/models?pageSize=1000{}", token.unwrap_or_default())
    }

    fn list(&self, response: &Value) -> Option<List> {
        let models = response["models"].as_array()?.iter().filter_map(model);
        Some(List {
            models: models.collect(),
            next: response["nextPageToken"].as_str().map(Into::into),
        })
    }
}

/// Models that cannot write text, such as those for embeddings, are left out.
fn model(entry: &Value) -> Option<Model> {
    let methods = entry["supportedGenerationMethods"].as_array()?;
    if !methods.iter().any(|method| method == "generateContent") {
        return None;
    }
    let id = entry["name"].as_str()?;
    let id = id.strip_prefix("models/").unwrap_or(id);
    Some(Model {
        name: name(&entry["displayName"], id),
        context_window: tokens(&entry["inputTokenLimit"]),
        output_limit: tokens(&entry["outputTokenLimit"]),
        capabilities: Capabilities {
            reasoning: entry["thinking"].as_bool(),
            ..Capabilities::default()
        },
        ..Model::new(id)
    })
}
