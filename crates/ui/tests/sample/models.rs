//! Providers and models as somebody might have set them up.

use mia_domain::OptionValue;
use mia_models::{
    Capabilities, Helper, HelperSettings, KeySource, Model, Provider, Proxy, Runner, Settings,
    presets,
};
use serde_json::Value;
use uuid::Uuid;

/// Ten providers with thirty models each, the first five known to mia.
pub fn many() -> Settings {
    let known = presets().into_iter().enumerate().map(|(nth, preset)| {
        let mut provider = preset.provider(Uuid::from_u128(nth as u128 + 1).into());
        provider.models = models(preset.name, &preset.options);
        provider
    });
    let mut providers: Vec<_> = known.collect();
    for (nth, (name, host)) in [
        ("Team gateway", "https://gateway.example.com/llm/openai/v1"),
        ("研发内网", "http://10.20.30.40:8000/v1"),
        ("LM Studio", "http://localhost:1234/v1"),
        (
            "vLLM on the big machine under the desk",
            "http://192.0.2.7:8000/v1",
        ),
        ("Staging", "https://staging.example.com/v1"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut provider = Provider {
            id: Uuid::from_u128(nth as u128 + 6).into(),
            name: name.into(),
            base_url: host.into(),
            key: KeySource::Keyring,
            ..providers[3].clone()
        };
        provider.headers = [("X-Team".into(), "blue".into())].into();
        provider.proxy = Proxy::Address("socks5://localhost:1080".into());
        providers.push(provider);
    }
    let mut helpers = HelperSettings::default();
    let writer = Runner::Model {
        provider: providers[0].id,
        model: providers[0].models[1].id.clone(),
        options: Default::default(),
    };
    helpers.set(Helper::Title, writer);
    helpers.set(Helper::CommitMessage, Runner::Agent(None));
    Settings { providers, helpers }
}

fn models(family: &str, options: &[mia_models::ModelOption]) -> Vec<Model> {
    let family = family.to_lowercase().replace(' ', "-");
    (0..30)
        .map(|n| {
            let mut model = Model::new(format!("{family}-{}.{}", 5 - n / 6, 5 - n % 6));
            if n % 4 > 0 {
                model.name = format!("{} {}.{}", family.to_uppercase(), 5 - n / 6, 5 - n % 6);
                model.context_window = Some(200_000 * (n % 4));
                model.output_limit = Some(64_000);
                model.capabilities = Capabilities {
                    images: Some(n % 3 > 0),
                    tools: Some(true),
                    reasoning: None,
                };
                model.options = options.to_vec();
                if let Some(first) = model.options.first_mut() {
                    first.spec.default = Some(OptionValue::Text("high".into()));
                }
            }
            model
        })
        .collect()
}

/// In the form in which they are kept.
pub fn stored(settings: &Settings) -> (String, Value) {
    let value = serde_json::to_value(settings).expect("it consists of plain values");
    (Settings::NAME.into(), value)
}
