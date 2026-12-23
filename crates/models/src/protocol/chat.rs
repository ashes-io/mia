//! OpenAI Chat Completions.

use serde_json::{Value, json};

use super::{Answer, Api, End, List, effort, join, name, tokens};
use crate::{Capabilities, Model, Prompt, Usage, presets};

pub const LIST: &str = "/models";

pub struct ChatCompletions;

pub fn bearer(key: Option<&str>) -> Vec<(&'static str, String)> {
    let key = key.map(|key| ("authorization", format!("Bearer {key}")));
    key.into_iter().collect()
}

impl Api for ChatCompletions {
    fn headers(&self, key: Option<&str>) -> Vec<(&'static str, String)> {
        bearer(key)
    }

    fn path(&self, _: &str) -> String {
        "/chat/completions".into()
    }

    fn request(&self, model: &Model, prompt: &Prompt) -> Value {
        let system = json!({"role": "system", "content": prompt.instructions});
        let user = json!({"role": "user", "content": prompt.input});
        let system = (!prompt.instructions.is_empty()).then_some(system);
        let messages: Value = system.into_iter().chain([user]).collect();
        json!({"model": model.id, "messages": messages})
    }

    fn answer(&self, response: &Value) -> Option<Answer> {
        let choice = response["choices"].as_array()?.first()?;
        let message = &choice["message"];
        let usage = &response["usage"];
        let content = &message["content"];
        let refusal = message["refusal"].as_str();
        Some(Answer {
            text: match content.as_str() {
                Some(text) => text.into(),
                // Mistral splits what its models think from what they say.
                None => join(content, |part| part["type"] == "text"),
            },
            end: match refusal.or(choice["finish_reason"].as_str()) {
                // Other servers have more words for a regular end.
                None | Some("") => End::Done,
                Some("length") => End::OutputLimit,
                Some(reason) if refusal.is_some() || reason == "content_filter" => {
                    End::Other(reason.into())
                }
                Some(_) => End::Done,
            },
            usage: Usage {
                input: usage["prompt_tokens"].as_u64(),
                output: usage["completion_tokens"].as_u64(),
            },
        })
    }

    fn list_path(&self, _: Option<&str>) -> String {
        LIST.into()
    }

    fn list(&self, response: &Value) -> Option<List> {
        list(response)
    }
}

/// OpenAI only names its models. OpenRouter also says what they can do, in fields of its own.
pub fn list(response: &Value) -> Option<List> {
    let models = response["data"].as_array()?.iter().filter_map(model);
    Some(List {
        models: models.collect(),
        next: None,
    })
}

fn model(entry: &Value) -> Option<Model> {
    let id = entry["id"].as_str()?;
    let lists = |list: &Value, name: &str| Some(list.as_array()?.iter().any(|item| item == name));
    let parameters = &entry["supported_parameters"];
    let levels = entry["reasoning"]["supported_efforts"].as_array();
    let levels = levels.into_iter().flatten().filter_map(Value::as_str);
    let reasoning = entry["reasoning"].as_object().map(|_| true);
    Some(Model {
        name: name(&entry["name"], id),
        context_window: tokens(&entry["context_length"]),
        output_limit: tokens(&entry["top_provider"]["max_completion_tokens"]),
        capabilities: Capabilities {
            images: lists(&entry["architecture"]["input_modalities"], "image"),
            tools: lists(parameters, "tools"),
            reasoning: reasoning.or(lists(parameters, "reasoning")),
        },
        options: effort(levels.collect(), presets::openrouter_effort),
        ..Model::new(id)
    })
}
