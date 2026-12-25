//! What the providers say about their models, and the presets to start from.

mod common;

use common::{PROTOCOLS, ask_with, choices, chosen, id, option, provider, text};
use mia_domain::{OptionKind, OptionValue};
use mia_models::{
    CallError, Cancel, Capabilities, KeySource, Model, ModelOption, ProcessEnvironment, Protocol,
    VALUE, presets,
};
use mock_api::MockApi;
use serde_json::json;

fn list(mock: &MockApi, protocol: Protocol) -> Result<Vec<Model>, CallError> {
    provider(mock, protocol).list_models(&ProcessEnvironment, &Cancel::new())
}

fn effort(levels: &[&str], request: serde_json::Value) -> ModelOption {
    let mut effort = option("effort", choices(levels), request);
    effort.spec.label = "Reasoning effort".into();
    effort.spec.sets_effort = true;
    effort
}

#[test]
fn all_that_a_list_says_about_a_model_is_taken_over() {
    let offered = || {
        mock_api::Model::new("m-1")
            .name("Model One")
            .context(200_000)
            .output(64_000)
            .images(true)
            .efforts(&["max", "low", "high"])
    };
    let expected = |tools, images, options| Model {
        id: "m-1".into(),
        name: "Model One".into(),
        context_window: Some(200_000),
        output_limit: Some(64_000),
        capabilities: Capabilities {
            images,
            tools,
            reasoning: Some(true),
        },
        options,
    };
    let openrouter = json!({"reasoning": {"effort": VALUE}});
    let levels = ["low", "high", "max"];
    for (protocol, model) in [
        (
            Protocol::AnthropicMessages,
            expected(
                None,
                Some(true),
                vec![effort(&levels, json!({"output_config": {"effort": VALUE}}))],
            ),
        ),
        (
            Protocol::OpenAiResponses,
            expected(None, Some(true), vec![effort(&levels, openrouter.clone())]),
        ),
        (
            Protocol::OpenAiChat,
            expected(None, Some(true), vec![effort(&levels, openrouter)]),
        ),
        (Protocol::Gemini, expected(None, None, vec![])),
    ] {
        let mock = MockApi::start();
        mock.offer([offered()]);
        assert_eq!(list(&mock, protocol).unwrap(), [model], "{protocol:?}");
    }
}

#[test]
fn what_a_list_leaves_out_stays_unknown_and_is_not_taken_for_missing() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        mock.offer([mock_api::Model::new("m-1")]);
        assert_eq!(list(&mock, protocol).unwrap(), [Model::new("m-1")]);
    }
    let mock = MockApi::start();
    mock.offer([mock_api::Model::new("m-1").images(false).efforts(&[])]);
    let model = list(&mock, Protocol::AnthropicMessages).unwrap().remove(0);
    assert_eq!(model.capabilities.images, Some(false));
    assert_eq!(model.capabilities.reasoning, Some(false));
    assert_eq!(model.options, []);
}

#[test]
fn a_list_in_several_pages_is_read_to_its_end() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        let ids: Vec<_> = (0..2500).map(|n| format!("m-{n}")).collect();
        mock.offer(ids.iter().map(mock_api::Model::new));
        let models = list(&mock, protocol).unwrap();
        let listed: Vec<_> = models.into_iter().map(|model| model.id).collect();
        assert_eq!(listed, ids, "{protocol:?}");
    }
}

#[test]
fn a_provider_without_a_list_says_so() {
    let mock = MockApi::start();
    let error = list(&mock, Protocol::OpenAiChat).unwrap_err();
    assert!(matches!(error, CallError::WrongAddress { .. }));
}

#[test]
fn every_preset_is_a_provider_that_works_once_its_key_is_there() {
    for preset in presets() {
        let provider = preset.provider(id(7));
        assert_eq!(provider.id, id(7));
        assert_eq!(provider.problems(), [], "{}", preset.name);
        assert!(!matches!(provider.key, KeySource::Keyring));

        // Its options are accepted as they are, with any value they allow.
        let model = Model {
            options: preset.options,
            ..Model::new("m-1")
        };
        assert_eq!(model.problems(), []);
        for option in &model.options {
            let value = match &option.spec.kind {
                OptionKind::Choice(choices) => text(&choices[0].value),
                OptionKind::Number { max, .. } => OptionValue::Number(*max),
                OptionKind::Switch => OptionValue::Switch(true),
                OptionKind::Text => text("a"),
            };
            let mock = MockApi::start();
            let values = chosen(&[(&option.spec.id, value)]);
            let here = common::provider(&mock, provider.protocol);
            ask_with(&here, &model, &values).unwrap();
        }
    }
}
