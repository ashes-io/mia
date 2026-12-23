//! Providers that lead to the mock server.
#![allow(dead_code, reason = "each test program uses a part of this")]

use std::{collections::BTreeMap, env, process::Command};

use mia_domain::{Choice, OptionKind, OptionSpec, OptionValue, ProviderId};
use mia_models::{
    CallError, Cancel, Completion, Model, ModelOption, Prompt, Protocol, Provider, Proxy,
};
use mock_api::MockApi;
use serde_json::Value;
use uuid::Uuid;

pub const PROTOCOLS: [Protocol; 4] = [
    Protocol::AnthropicMessages,
    Protocol::OpenAiResponses,
    Protocol::OpenAiChat,
    Protocol::Gemini,
];

pub const PROMPT: Prompt = Prompt {
    instructions: "Be brief.",
    input: "Say something.",
};

pub type Chosen = BTreeMap<String, OptionValue>;

pub fn id(n: u128) -> ProviderId {
    Uuid::from_u128(n).into()
}

/// A provider at this server, by the rules its protocol has for addresses.
pub fn provider_at(url: &str, protocol: Protocol) -> Provider {
    let version = match protocol {
        Protocol::OpenAiResponses | Protocol::OpenAiChat => "/v1",
        Protocol::AnthropicMessages | Protocol::Gemini => "",
    };
    let mut provider = Provider::new(id(1), "Mock", protocol, format!("{url}{version}"));
    provider.proxy = Proxy::None;
    provider.retries = 0;
    provider
}

pub fn provider(mock: &MockApi, protocol: Protocol) -> Provider {
    provider_at(&mock.url(), protocol)
}

pub fn ask(provider: &Provider) -> Result<Completion, CallError> {
    ask_with(provider, &Model::new("m-1"), &Chosen::new())
}

pub fn ask_with(
    provider: &Provider,
    model: &Model,
    chosen: &Chosen,
) -> Result<Completion, CallError> {
    provider.ask(model, chosen, &PROMPT, &Cancel::new())
}

pub fn chosen(values: &[(&str, OptionValue)]) -> Chosen {
    let values = values.iter();
    values
        .map(|(id, value)| (id.to_string(), value.clone()))
        .collect()
}

pub fn text(value: &str) -> OptionValue {
    OptionValue::Text(value.into())
}

pub fn option(id: &str, kind: OptionKind, request: Value) -> ModelOption {
    ModelOption {
        spec: OptionSpec {
            id: id.into(),
            label: id.into(),
            kind,
            default: None,
        },
        request,
    }
}

pub fn choices(values: &[&str]) -> OptionKind {
    let choice = |value: &&str| Choice {
        value: value.to_string(),
        label: value.to_string(),
    };
    OptionKind::Choice(values.iter().map(choice).collect())
}

/// Runs the ignored test with this name in a process of its own, where the environment can be
/// whatever the test needs, and returns what it printed.
pub fn run_in(command: &mut Command, test: &str) -> String {
    let output = command
        .args([test, "--exact", "--ignored", "--nocapture"])
        .output()
        .expect("the test program runs");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{test}: {text}{errors}");
    assert!(text.contains("1 passed"), "there is no test {test}: {text}");
    text + &errors
}

/// This very program, to run one of its tests with [`run_in`].
pub fn this_program() -> Command {
    Command::new(env::current_exe().unwrap())
}
