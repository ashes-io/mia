//! What is stored, and that what was stored earlier can still be read.

mod common;

use common::{chosen, id, text};
use mia_domain::{AgentChoice, AgentId, Selection};
use mia_models::{
    Capabilities, Helper, KeySource, Model, Protocol, Provider, Proxy, Runner, Settings, presets,
};
use mia_store::{Change, Store};
use serde_json::json;

fn some_settings() -> Settings {
    let mut settings = Settings::default();
    for (n, preset) in presets().into_iter().enumerate() {
        let mut provider = preset.provider(id(n as u128));
        provider.headers = [("X-Team".into(), "blue".into())].into();
        provider.models = vec![Model {
            context_window: Some(200_000),
            capabilities: Capabilities {
                images: Some(false),
                ..Capabilities::default()
            },
            options: preset.options,
            ..Model::new("m-1")
        }];
        provider.models[0].options[0].spec.default = Some(text("low"));
        settings.providers.push(provider);
    }
    settings.providers[1].key = KeySource::Keyring;
    settings.providers[2].proxy = Proxy::Address("socks5://localhost:1080".into());
    let agent = AgentChoice {
        agent: AgentId("claude".into()),
        selection: Selection::default(),
    };
    settings.helpers.set(Helper::Title, Runner::Rule);
    settings
        .helpers
        .set(Helper::PullRequest, Runner::Agent(Some(agent)));
    let runner = Runner::Model {
        provider: id(0),
        model: "m-1".into(),
        options: chosen(&[("effort", text("high"))]),
    };
    settings.helpers.set(Helper::CommitMessage, runner);
    settings
}

#[test]
fn settings_come_back_from_the_store_as_they_were() {
    let folder = tempfile::tempdir().unwrap();
    let settings = some_settings();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    let json = serde_json::to_value(&settings).unwrap();
    store
        .save(&[Change::Setting(Settings::NAME, &json)])
        .unwrap();
    drop(store);

    let (_, mut state) = Store::open(folder.path()).unwrap();
    let json = state.settings.remove(Settings::NAME).unwrap();
    assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), settings);
}

#[test]
fn settings_with_only_the_fields_that_are_required_can_be_read() {
    let json = json!({
        "providers": [{
            "id": id(1), "name": "Local", "protocol": "OpenAiChat", "base_url": "http://localhost:1234/v1",
            "models": [{
                "id": "m-1", "name": "M", "from_the_future": 1,
                "options": [{"id": "effort", "label": "Effort", "kind": "Text", "request": {"effort": "{value}"}}],
            }],
        }],
        "helpers": {"Title": {"Model": {"provider": id(1), "model": "m-1"}}},
    });
    let settings: Settings = serde_json::from_value(json).unwrap();
    let (provider, model) = settings.model(id(1), "m-1").unwrap();
    let mut expected = Provider::new(
        id(1),
        "Local",
        Protocol::OpenAiChat,
        "http://localhost:1234/v1",
    );
    expected.models = provider.models.clone();
    assert_eq!(*provider, expected);
    assert_eq!((provider.timeout.get(), provider.retries), (60, 2));
    assert_eq!(model.capabilities, Capabilities::default());
    assert_eq!(model.options[0].spec.default, None);

    let nothing: Settings = serde_json::from_value(json!({})).unwrap();
    assert_eq!(nothing, Settings::default());
}

#[test]
fn a_models_options_are_described_as_those_of_agents_are() {
    let settings = some_settings();
    let (_, model) = settings.model(id(0), "m-1").unwrap();
    let spec = model.spec();
    assert_eq!(
        (spec.id.as_str(), spec.context_window),
        ("m-1", Some(200_000))
    );
    let chosen = Selection {
        model: Some("m-1".into()),
        options: chosen(&[("effort", text("high")), ("speed", text("high"))]),
    };
    let problems = chosen.problems(&spec);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].0, "speed");
}
