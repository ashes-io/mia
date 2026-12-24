//! What saves the user from typing: providers with their addresses, and the options that are
//! known today. All of it can be changed after it is chosen. Models are not here, because every
//! one of these providers lists its own.

use mia_domain::{Choice, OptionKind, OptionSpec, ProviderId};
use serde_json::{Value, json};

use crate::{KeySource, ModelOption, Protocol, Provider, Proxy, VALUE};

/// A provider to start from.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    pub protocol: Protocol,
    pub base_url: &'static str,
    pub key: KeySource,
    pub proxy: Proxy,
    /// Options its models may take, for a model whose own options the provider does not list.
    pub options: Vec<ModelOption>,
}

impl Preset {
    pub fn provider(&self, id: ProviderId) -> Provider {
        Provider {
            key: self.key.clone(),
            proxy: self.proxy.clone(),
            ..Provider::new(id, self.name, self.protocol, self.base_url)
        }
    }
}

pub fn presets() -> Vec<Preset> {
    let environment = |name: &str| KeySource::Environment(name.into());
    vec![
        Preset {
            name: "Anthropic",
            protocol: Protocol::AnthropicMessages,
            base_url: "https://api.anthropic.com",
            key: environment("ANTHROPIC_API_KEY"),
            proxy: Proxy::Environment,
            options: vec![
                anthropic_effort(vec!["low", "medium", "high", "xhigh", "max"]),
                thinking_budget(
                    1024.0,
                    json!({"thinking": {"type": "enabled", "budget_tokens": VALUE}}),
                ),
            ],
        },
        Preset {
            name: "OpenAI",
            protocol: Protocol::OpenAiResponses,
            base_url: "https://api.openai.com/v1",
            key: environment("OPENAI_API_KEY"),
            proxy: Proxy::Environment,
            options: vec![
                effort(EFFORTS.into(), json!({"reasoning": {"effort": VALUE}})),
                choice(
                    "verbosity",
                    "Verbosity",
                    &["low", "medium", "high"],
                    json!({"text": {"verbosity": VALUE}}),
                ),
            ],
        },
        Preset {
            name: "Google Gemini",
            protocol: Protocol::Gemini,
            base_url: "https://generativelanguage.googleapis.com",
            key: environment("GEMINI_API_KEY"),
            proxy: Proxy::Environment,
            options: vec![
                effort(
                    vec!["minimal", "low", "medium", "high"],
                    json!({"generationConfig": {"thinkingConfig": {"thinkingLevel": VALUE}}}),
                ),
                thinking_budget(
                    0.0,
                    json!({"generationConfig": {"thinkingConfig": {"thinkingBudget": VALUE}}}),
                ),
            ],
        },
        Preset {
            name: "OpenRouter",
            protocol: Protocol::OpenAiChat,
            base_url: "https://openrouter.ai/api/v1",
            key: environment("OPENROUTER_API_KEY"),
            proxy: Proxy::Environment,
            options: vec![openrouter_effort(EFFORTS.into()), temperature()],
        },
        Preset {
            name: "Ollama",
            protocol: Protocol::OpenAiChat,
            base_url: "http://localhost:11434/v1",
            key: KeySource::None,
            // It runs on this machine, which a proxy would look for in the wrong place.
            proxy: Proxy::None,
            options: vec![
                effort(
                    vec!["none", "low", "medium", "high", "max"],
                    json!({"reasoning_effort": VALUE}),
                ),
                temperature(),
            ],
        },
    ]
}

/// All levels of effort in use, from the least to the most.
const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

pub(crate) fn anthropic_effort(levels: Vec<&str>) -> ModelOption {
    effort(levels, json!({"output_config": {"effort": VALUE}}))
}

pub(crate) fn openrouter_effort(levels: Vec<&str>) -> ModelOption {
    effort(levels, json!({"reasoning": {"effort": VALUE}}))
}

/// The levels in order, with any that mia has not heard of at the end.
fn effort(mut levels: Vec<&str>, request: Value) -> ModelOption {
    let rank = |level: &&str| EFFORTS.iter().position(|known| known == level);
    levels.sort_by_key(|level| rank(level).unwrap_or(usize::MAX));
    sets_effort(choice("effort", "Reasoning effort", &levels, request))
}

fn choice(id: &str, label: &str, values: &[&str], request: Value) -> ModelOption {
    let choices = values.iter().map(|value| Choice {
        value: value.to_string(),
        label: value.to_string(),
    });
    option(id, label, OptionKind::Choice(choices.collect()), request)
}

/// Models before the levels of effort take a number of tokens instead.
fn thinking_budget(min: f64, request: Value) -> ModelOption {
    let kind = OptionKind::Number {
        min,
        max: 32768.0,
        step: 1.0,
    };
    sets_effort(option("thinking_budget", "Thinking budget", kind, request))
}

fn sets_effort(mut option: ModelOption) -> ModelOption {
    option.spec.sets_effort = true;
    option
}

fn temperature() -> ModelOption {
    let kind = OptionKind::Number {
        min: 0.0,
        max: 2.0,
        step: 0.1,
    };
    let request = json!({"temperature": VALUE});
    option("temperature", "Temperature", kind, request)
}

fn option(id: &str, label: &str, kind: OptionKind, request: Value) -> ModelOption {
    ModelOption {
        spec: OptionSpec {
            id: id.into(),
            label: label.into(),
            kind,
            default: None,
            sets_effort: false,
        },
        request,
    }
}
