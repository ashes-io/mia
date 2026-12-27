//! What a user sets, and what comes of it.

extern crate gpui_kit as gpui;

#[allow(
    dead_code,
    unused_imports,
    reason = "each test program uses a part of this"
)]
mod sample;
#[path = "../../models/tests/common/server.rs"]
mod server;
mod user;

use std::{collections::BTreeMap, fs, net::TcpListener};

use gpui_kit::{
    Role, TestAppContext,
    component::{ActiveTheme as _, ThemeMode},
    px,
};
use jiff::SignedDuration;
use mia_browser::{DownloadError, Fetched, NoBrowser, Program};
use mia_domain::*;
use mia_models::{
    CallError, Cancel, Helper, KeySource, Model, ModelOption, Protocol, Provider, Proxy, Runner,
    Settings, presets,
};
use mia_store::{Change, Store};
use mia_ui::Language;
use mock_api::{Answer, Failure, MockApi};
use serde_json::json;
use server::answer_once;
use user::User;
use uuid::Uuid;

/// Someone who has come to this part of the settings, in a window so tall that nobody scrolls.
async fn in_settings<'a>(part: &str, settings: Settings, cx: &'a mut TestAppContext) -> User<'a> {
    // Keys are looked up and calls are made on threads of their own.
    cx.executor().allow_parking();
    let mut workbench = Workbench::default();
    let value = serde_json::to_value(settings).unwrap();
    workbench.settings.insert(Settings::NAME.into(), value);
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 4000.);
    user.press("ctrl-,");
    user.click(part);
    user
}

#[gpui_kit::test]
async fn the_part_that_is_open_can_be_seen_in_a_narrow_window(cx: &mut TestAppContext) {
    let mut user = in_settings("Helpers", Settings::default(), cx).await;
    user.resize(480., 700.);
    let place = user.place_in("settings", "Helpers");
    assert!(place.x > px(0.) && place.x < px(480.), "{place:?}");
}

#[gpui_kit::test]
async fn no_part_looks_chosen_while_the_user_searches_the_settings(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", Settings::default(), cx).await;
    let selected_tabs = |user: &mut User, scope: &'static str| {
        user.see(|window| {
            use gpui_kit::test::TestWindowExt as _;
            window
                .within(scope)
                .find_all_by_role(Role::Tab)
                .into_iter()
                .filter(|tab| tab.selected() == Some(true))
                .filter_map(|tab| tab.label().map(str::to_owned))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(selected_tabs(&mut user, "parts"), ["Look and language"]);

    user.fill("Search the settings", "browser");
    assert_eq!(selected_tabs(&mut user, "parts"), Vec::<String>::new());

    // In a narrow window where the parts stand in a row above the page, none looks chosen either.
    user.resize(480., 700.);
    assert_eq!(selected_tabs(&mut user, "settings"), Vec::<String>::new());

    // Clicking the same part again leaves the search and marks it once more.
    user.resize(1400., 4000.);
    user.click("Look and language");
    assert_eq!(selected_tabs(&mut user, "parts"), ["Look and language"]);
}

/// The providers as they were last kept.
fn kept(user: &User) -> Vec<Provider> {
    let kept = user.kept(Settings::NAME).expect("something was kept");
    serde_json::from_value::<Settings>(kept).unwrap().providers
}

fn provider(n: u128, name: &str) -> Provider {
    let url = "https://api.example.com/v1";
    Provider::new(Uuid::from_u128(n).into(), name, Protocol::OpenAiChat, url)
}

fn with_providers(providers: impl IntoIterator<Item = Provider>) -> Settings {
    Settings {
        providers: providers.into_iter().collect(),
        ..Settings::default()
    }
}

#[gpui_kit::test]
async fn theme_and_language_change_at_once(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", Settings::default(), cx).await;
    user.click("Dark");
    assert_eq!(user.cx.read(|cx| cx.theme().mode), ThemeMode::Dark);
    user.click("简体中文");
    assert!(user.sees("外观和语言"));
}

#[gpui_kit::test]
async fn the_whole_of_mia_becomes_larger(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", Settings::default(), cx).await;
    user.click("100 %");
    user.click("125 %");
    assert!(user.sees("125 %"));
    user.press("ctrl-0");
    assert!(user.sees("100 %"));
}

#[gpui_kit::test]
async fn a_terminal_has_letters_and_shortcuts_to_the_users_liking(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", Settings::default(), cx).await;
    user.fill("Size of letters in a terminal", "99");
    user.press("enter");
    let problem = "This must be a whole number from 8 to 32";
    assert_eq!(user.names(Role::Alert), [problem]);
    user.fill("Size of letters in a terminal", "16");
    user.click("Keys");
    user.click("Go to Mia");
    user.pause();
    let kept = user.kept("window").unwrap();
    assert_eq!(
        (&kept["terminal_font"], &kept["takes_keys"]),
        (&json!(16), &json!(true))
    );
}

#[gpui_kit::test]
async fn mia_starts_at_login_if_the_user_wants_it(cx: &mut TestAppContext) {
    let mut user = in_settings("Start and version", Settings::default(), cx).await;
    user.click("Start when you log in");
    assert!(user.backstage.starts_at_login.get());
    user.click("Start when you log in");
    assert!(!user.backstage.starts_at_login.get());
}

#[gpui_kit::test]
async fn a_known_provider_is_added_with_two_clicks(cx: &mut TestAppContext) {
    let mut user = in_settings("Providers", Settings::default(), cx).await;
    assert!(user.sees("No provider yet"));
    user.click("Add a provider");
    user.click("Ollama");
    assert_eq!(user.kept(Settings::NAME), None, "it is not added yet");
    user.click("Add the provider");
    let [ollama] = &kept(&user)[..] else {
        panic!("{:?}", kept(&user));
    };
    assert_eq!(
        (&*ollama.name, &*ollama.base_url, &ollama.key),
        ("Ollama", "http://localhost:11434/v1", &KeySource::None)
    );
    assert!(user.sees("How Mia reaches this provider"));

    user.click("Back to Providers");
    user.click("Ollama, OpenAI Chat Completions  ·  localhost:11434, No models");
    assert!(user.sees("How Mia reaches this provider"));
}

#[gpui_kit::test]
async fn a_provider_mia_has_never_heard_of_is_added_once_nothing_is_missing(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Providers", with_providers([provider(1, "Home")]), cx).await;
    user.click("Add a provider");
    user.click("Another one");
    user.click("No key");
    user.click("Add the provider");
    assert_eq!(
        user.names(Role::Alert),
        [
            "Fill this in",
            "The address must begin with http:// or https://, name a server and have no query"
        ]
    );
    user.fill("Name", "home");
    user.fill("Address", "http://10.0.0.7:8000/v1/");
    user.press("enter");
    assert_eq!(user.names(Role::Alert), ["Something else has this name"]);
    user.fill("Name", "Work");
    user.click("Protocol");
    user.press("down enter");
    assert_eq!(user.names(Role::Alert), [""; 0]);
    assert_eq!(user.kept(Settings::NAME), None, "it is not added yet");

    user.click("Add the provider");
    let providers = kept(&user);
    assert_eq!(providers.len(), 2);
    let mut expected = Provider::new(
        providers[1].id,
        "Work",
        Protocol::Gemini,
        "http://10.0.0.7:8000/v1/",
    );
    expected.key = KeySource::None;
    assert_eq!(providers[1], expected);
}

#[gpui_kit::test]
async fn every_change_to_a_provider_is_kept_at_once(cx: &mut TestAppContext) {
    let mut user = in_settings("Providers", with_providers([provider(1, "Home")]), cx).await;
    user.click("Home, OpenAI Chat Completions  ·  api.example.com, No models");
    user.fill("Name", "Work");
    user.fill("Address", "https://gateway.example.com/openai/v1");
    user.click("Environment");
    user.fill("Variable", "GATEWAY_KEY");
    user.wait_to_see(
        "The environment variable GATEWAY_KEY is not set, at least not for Mia. If you have just \
         set it, start Mia again; one that only a shell sets is missing when Mia is started from \
         the desktop.",
    );
    user.click("Headers, limits, proxy");
    user.click("Add a header");
    user.fill("Header", "X-Gateway-Key");
    user.fill("Value", "key={key}");
    user.fill("Time limit", "120");
    user.fill("Retries", "0");
    user.click("Another");
    user.fill("Address of the proxy", "socks5://localhost:1080");

    let [provider] = &kept(&user)[..] else {
        panic!("{:?}", kept(&user));
    };
    let mut expected = Provider::new(
        Uuid::from_u128(1).into(),
        "Work",
        Protocol::OpenAiChat,
        "https://gateway.example.com/openai/v1",
    );
    expected.key = KeySource::Environment("GATEWAY_KEY".into());
    expected.headers = [("X-Gateway-Key".into(), "key={key}".into())].into();
    expected.timeout = 120.try_into().unwrap();
    expected.retries = 0;
    expected.proxy = Proxy::Address("socks5://localhost:1080".into());
    assert_eq!(*provider, expected);

    user.click("Remove the header");
    user.click("Like the system");
    let [provider] = &kept(&user)[..] else {
        panic!("{:?}", kept(&user));
    };
    assert_eq!(provider.headers, Default::default());
    assert_eq!(provider.proxy, Proxy::Environment);
}

#[gpui_kit::test]
async fn a_wrong_value_is_said_at_its_field_and_not_kept(cx: &mut TestAppContext) {
    let sound = provider(1, "Home");
    let settings = with_providers([sound.clone(), provider(2, "Work")]);
    let mut user = in_settings("Providers", settings, cx).await;
    user.click("Home, OpenAI Chat Completions  ·  api.example.com, No models");
    user.click("Headers, limits, proxy");
    user.click("Another");
    user.click("Add a header");
    let whole = |max| format!("This must be a whole number from {max}");
    let address =
        "The address must begin with http:// or https://, name a server and have no query";
    for (field, value, problem, right) in [
        ("Name", "", "Fill this in", "Home"),
        ("Name", "WORK", "Something else has this name", "Home"),
        (
            "Address",
            "api.example.com",
            address,
            "https://api.example.com/v1",
        ),
        (
            "Address",
            "https://me:secret@api.example.com",
            "A password in the address would be stored as plain text; use the key instead",
            "https://api.example.com/v1",
        ),
        ("Time limit", "0", &whole("1 to 3,600"), "60"),
        ("Time limit", "soon", &whole("1 to 3,600"), "60"),
        ("Retries", "11", &whole("0 to 10"), "2"),
        (
            "Address of the proxy",
            "localhost:port",
            "The proxy must look like http://host:port or socks5://host:port",
            "http://localhost:1",
        ),
    ] {
        user.fill(field, value);
        let alert = user.find(field).bounds();
        user.press("enter");
        assert_eq!(user.names(Role::Alert), [problem], "{field}: {value}");
        let shown = user.see(|window| {
            use gpui_kit::test::TestQueryExt as _;
            window.find_by_label(problem).bounds()
        });
        assert!(shown.top() >= alert.top() && shown.top() < alert.bottom() + gpui_kit::px(20.));
        user.fill(field, right);
        assert_eq!(user.names(Role::Alert), [""; 0], "{field}: {right}");
    }
    let kept = kept(&user);
    assert_eq!(kept[0].name, "Home");
    assert_eq!(kept[0].base_url, sound.base_url);
    let everything = format!("{:?}", user.backstage.sent.borrow());
    for wrong in ["secret", "WORK", "soon"] {
        assert!(!everything.contains(wrong), "{wrong} was kept");
    }
}

#[gpui_kit::test]
async fn a_header_that_holds_a_secret_is_not_kept(cx: &mut TestAppContext) {
    let mut user = in_settings("Providers", with_providers([provider(1, "Home")]), cx).await;
    user.click("Home, OpenAI Chat Completions  ·  api.example.com, No models");
    user.click("Headers, limits, proxy");
    user.click("Add a header");
    user.fill("Value", "Bearer abc");
    user.fill("Header", "Authorization");
    user.pause();
    assert_eq!(
        user.names(Role::Alert),
        [
            "The header Authorization would be stored as plain text; write {key} where the key belongs"
        ]
    );
    assert_eq!(user.kept(Settings::NAME), None);
    user.fill("Value", "Bearer {key}");
    assert_eq!(kept(&user)[0].headers["Authorization"], "Bearer {key}");
}

#[gpui_kit::test]
async fn a_provider_is_removed_after_one_question(cx: &mut TestAppContext) {
    let settings = with_providers([provider(1, "Home"), provider(2, "Work")]);
    let mut user = in_settings("Providers", settings, cx).await;
    user.click("Home, OpenAI Chat Completions  ·  api.example.com, No models");
    user.click("Remove Home…");
    assert!(user.sees("Remove Home from Mia?"));
    assert_eq!(user.kept(Settings::NAME), None);
    user.click("Remove Home");
    assert_eq!(kept(&user), [provider(2, "Work")]);
    assert!(user.sees("Work, OpenAI Chat Completions  ·  api.example.com, No models"));
}

#[gpui_kit::test]
async fn settings_that_make_no_sense_are_left_alone_until_the_user_gives_them_up(
    cx: &mut TestAppContext,
) {
    let mut workbench = Workbench::default();
    let odd = serde_json::json!({ "providers": "all of them" });
    workbench.settings.insert(Settings::NAME.into(), odd);
    let mut user = User::of(workbench, cx).await;
    user.press("ctrl-,");
    for part in ["Models", "Providers"] {
        user.click(part);
        assert!(!user.sees("Add a provider"), "{part}");
    }
    user.click("Start over…");
    assert_eq!(user.kept(Settings::NAME), None);
    user.click("Start over");
    assert_eq!(kept(&user), []);
    assert!(user.sees("No provider yet"));
}

// Keys

/// Any few letters of it are enough to recognise it.
const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";

fn reveals_the_key(text: &str) -> bool {
    text.contains("QZQZ")
}

#[gpui_kit::test]
async fn a_key_goes_to_the_keyring_and_can_be_seen_nowhere(cx: &mut TestAppContext) {
    let mock = MockApi::start();
    mock.offer([mock_api::Model::new("m-1")]);
    let mut home = provider(1, "Home");
    home.base_url = format!("{}/v1", mock.url());
    home.proxy = Proxy::None;
    let mut user = in_settings("Providers", with_providers([home.clone()]), cx).await;
    let row = format!(
        "Home, OpenAI Chat Completions  ·  {}, No models",
        mock.url().trim_start_matches("http://")
    );
    user.click(&row);
    user.click("Keyring");
    user.click("Key");
    user.type_in(KEY);
    assert!(!reveals_the_key(&user.everything()));
    user.click("Store the key");
    user.wait_to_see("Stored in the system keyring");
    assert!(!reveals_the_key(&user.everything()));

    // The key works, and it is nowhere among what mia keeps.
    let kept = kept(&user).remove(0);
    assert_eq!(kept.key, KeySource::Keyring);
    let secrets = user.backstage.secrets.borrow().clone();
    kept.list_models(&secrets, &Cancel::new()).unwrap();
    assert!(!reveals_the_key(&format!(
        "{:?}",
        user.backstage.sent.borrow()
    )));
    let folder = tempfile::tempdir().unwrap();
    let (mut store, _) = Store::open(folder.path()).unwrap();
    let value = user.kept(Settings::NAME).unwrap();
    store
        .save(&[Change::Setting(Settings::NAME, &value)])
        .unwrap();
    for entry in fs::read_dir(folder.path()).unwrap() {
        let file = entry.unwrap().path();
        if file.is_file() {
            assert!(!reveals_the_key(&String::from_utf8_lossy(
                &fs::read(file).unwrap()
            )));
        }
    }

    // Undoing does not bring it back.
    user.click("Replace the key");
    user.press("ctrl-z");
    user.click("Store the key");
    user.wait_to_see("Enter the key");
    user.click("Cancel");
    user.wait_to_see("Stored in the system keyring");

    // It belongs to its address.
    let address = kept.base_url.clone();
    user.fill("Address", &format!("{}/v2", mock.url()));
    user.wait_to_see(&format!(
        "The key was entered for {address} and goes nowhere else. Enter it again for this address."
    ));
    user.fill("Address", &address);
    user.wait_to_see("Stored in the system keyring");

    user.click("Remove Home…");
    user.click("Remove Home");
    user.wait(|user| {
        let secrets = user.backstage.secrets.borrow().clone();
        kept.check_key(&secrets) == Err(CallError::MissingKey)
    });
}

#[gpui_kit::test]
async fn a_new_provider_comes_with_its_key(cx: &mut TestAppContext) {
    let mock = MockApi::start();
    let mut user = in_settings("Providers", Settings::default(), cx).await;
    user.click("Add a provider");
    user.click("Another one");
    user.fill("Name", "Home");
    user.fill("Address", &format!("{}/v1", mock.url()));
    user.click("Add the provider");
    user.wait_to_see("Enter the key");
    assert_eq!(user.kept(Settings::NAME), None);

    user.fill("Key", KEY);
    user.click("Add the provider");
    user.wait_to_see("How Mia reaches this provider");
    let secrets = user.backstage.secrets.borrow().clone();
    assert_eq!(kept(&user)[0].check_key(&secrets), Ok(()));
    user.wait_to_see("Stored in the system keyring");
}

#[gpui_kit::test]
async fn a_keyring_that_does_not_open_is_reported_at_the_key(cx: &mut TestAppContext) {
    let mut home = provider(1, "Home");
    home.key = KeySource::Keyring;
    let mut user = in_settings("Providers", with_providers([home]), cx).await;
    user.backstage.secrets.borrow_mut().broken = Some("it is locked and was not unlocked".into());
    user.click("Home, OpenAI Chat Completions  ·  api.example.com, No models");
    let complains = |user: &mut User| {
        let alerts = user.names(Role::Alert);
        alerts
            .iter()
            .any(|it| it.starts_with("The system keyring does not work"))
    };
    user.wait(complains);
}

// Models

/// A provider that leads to the mock server.
fn mocked(mock: &MockApi) -> Provider {
    let mut provider = provider(1, "House");
    provider.base_url = format!("{}/v1", mock.url());
    provider.proxy = Proxy::None;
    provider
}

fn begins_with(user: &mut User, role: Role, words: &str) -> bool {
    user.names(role).iter().any(|it| it.starts_with(words))
}

#[gpui_kit::test]
async fn from_nothing_to_a_tested_model_with_an_option_mia_has_never_heard_of(
    cx: &mut TestAppContext,
) {
    let mock = MockApi::start();
    mock.offer([
        mock_api::Model::new("house-1"),
        mock_api::Model::new("house-2"),
    ]);
    let mut user = in_settings("Models", Settings::default(), cx).await;
    user.click("Add a provider");
    user.click("Another one");
    user.fill("Name", "House");
    user.fill("Address", &format!("{}/v1", mock.url()));
    user.click("No key");
    user.click("Add the provider");
    user.click("Add models of House");
    user.wait_to_see("Add house-2");
    user.click("Add house-2");
    user.click("house-2, added");

    user.click("Add an option");
    user.click("One that Mia does not know…");
    user.click("Add the option");
    assert_eq!(user.names(Role::Alert), ["Fill this in"; 3]);
    user.fill("Name of the option", "Mood");
    user.fill("Allowed values", "calm, wild");
    user.fill("Adds to the request", r#"{"style": {"mood": "{value}"}}"#);
    assert_eq!(user.names(Role::Alert), [""; 0]);
    let sent = r#"{
  "model": "house-2",
  "messages": [
    {
      "role": "user",
      "content": "The question"
    }
  ],
  "style": {
    "mood": "wild"
  }
}"#;
    assert!(user.sees(sent), "{}", user.everything());
    assert_eq!(kept(&user)[0].models[0].options, []);
    user.click("Add the option");
    user.click("Default");
    user.click("wild");

    user.click("Test");
    user.wait(|user| begins_with(user, Role::Label, "Answered in "));
    let requests = mock.plain.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "house-2");
    assert_eq!(requests[0].http.body["style"], json!({ "mood": "wild" }));
    let option = &kept(&user)[0].models[0].options[0];
    assert_eq!((&*option.spec.id, &*option.spec.label), ("mood", "Mood"));
}

#[gpui_kit::test]
async fn everything_about_a_model_can_be_changed(cx: &mut TestAppContext) {
    let mut house = provider(1, "House");
    house.models = vec![Model::new("house-1"), Model::new("house-2")];
    let mut settings = with_providers([house]);
    settings.helpers.set(
        Helper::Title,
        Runner::Model {
            provider: Uuid::from_u128(1).into(),
            model: "house-1".into(),
            options: Default::default(),
        },
    );
    let mut user = in_settings("Models", settings, cx).await;
    user.click("house-1, house-1");
    user.fill("Id", "house-2");
    user.press("enter");
    assert_eq!(user.names(Role::Alert), ["Something else has this name"]);
    user.fill("Id", "house-1-large");
    user.fill("Name", "Large");
    user.fill("Context window", "200K");
    user.fill("Output limit", "plenty");
    user.press("enter");
    assert_eq!(
        user.names(Role::Alert),
        ["Write a number of tokens, such as 200000 or 200K"]
    );
    user.fill("Output limit", "64000");
    for (ability, answer) in [("Reads images", "Yes"), ("Calls tools", "No")] {
        user.click_in(ability, answer);
    }

    let mut expected = Model::new("house-1-large");
    expected.name = "Large".into();
    expected.context_window = Some(200_000);
    expected.output_limit = Some(64_000);
    expected.capabilities.images = Some(true);
    expected.capabilities.tools = Some(false);
    assert_eq!(kept(&user)[0].models[0], expected);
    user.click_in("Reads images", "Unknown");
    assert_eq!(kept(&user)[0].models[0].capabilities.images, None);

    // Whoever uses the model still finds it.
    let settings = user.kept(Settings::NAME).unwrap();
    let settings: Settings = serde_json::from_value(settings).unwrap();
    let Runner::Model { model, .. } = settings.helpers.runner(Helper::Title) else {
        panic!("{settings:?}");
    };
    assert_eq!(model, "house-1-large");

    user.click("Remove Large…");
    user.click("Remove Large");
    assert_eq!(kept(&user)[0].models, [Model::new("house-2")]);
}

#[gpui_kit::test]
async fn an_option_of_any_kind_can_be_described(cx: &mut TestAppContext) {
    let mut house = provider(1, "House");
    house.models = vec![Model::new("house-1")];
    let mut user = in_settings("Models", with_providers([house]), cx).await;
    user.click("house-1, house-1");
    user.click("Add an option");
    user.click("One that Mia does not know…");
    user.fill("Name of the option", "Warmth");
    user.click("A number");
    user.fill("From", "low");
    user.press("enter");
    assert_eq!(user.names(Role::Alert), ["This must be a number"]);
    user.fill("From", "1");
    user.fill("To", "1");
    user.press("enter");
    assert_eq!(user.names(Role::Alert), ["This must be more than 1"]);
    user.fill("To", "5");
    user.fill("Step", "0.5");
    let request = "Adds to the request";
    for (text, problem) in [
        ("{", "This is no JSON yet: look at line 1, character 1"),
        ("3", "The piece must be an object, in braces"),
        (
            r#"{"warmth": 3}"#,
            r#"Write "{value}" where the value goes"#,
        ),
    ] {
        user.fill(request, text);
        user.pause();
        assert_eq!(user.names(Role::Alert), [problem], "{text}");
    }
    user.fill(request, r#"{"warmth": "{value}"}"#);
    user.click("Add the option");

    user.click("Edit Warmth");
    user.fill("Default value", "2.5");
    user.click("Done");
    let kept_options = |user: &User| kept(user)[0].models[0].options.clone();
    let mut warmth = ModelOption {
        spec: OptionSpec {
            id: "warmth".into(),
            label: "Warmth".into(),
            kind: OptionKind::Number {
                min: 1.,
                max: 5.,
                step: 0.5,
            },
            default: Some(OptionValue::Number(2.5)),
            sets_effort: false,
        },
        request: json!({ "warmth": "{value}" }),
    };
    assert_eq!(kept_options(&user), [warmth.clone()]);

    // What was right becomes wrong when the other end moves, and right again.
    user.click("Edit Warmth");
    user.fill("From", "7");
    user.pause();
    assert_eq!(user.names(Role::Alert), ["This must be more than 7"]);
    assert_eq!(kept_options(&user), [warmth.clone()]);
    user.fill("From", "1");
    assert_eq!(user.names(Role::Alert), [""; 0]);
    user.click("Done");

    // A switch can do without a place for its value, and does not take the old default.
    user.click("Edit Warmth");
    user.click("On or off");
    user.fill(request, r#"{"warm": true}"#);
    warmth.spec.kind = OptionKind::Switch;
    warmth.spec.default = None;
    warmth.request = json!({ "warm": true });
    assert_eq!(kept_options(&user), [warmth]);

    user.click("Done");
    user.click("Remove Warmth…");
    user.click("Remove Warmth");
    assert_eq!(kept_options(&user), []);
}

#[gpui_kit::test]
async fn options_mia_knows_are_added_with_one_click(cx: &mut TestAppContext) {
    let mut house = provider(1, "House");
    house.protocol = Protocol::AnthropicMessages;
    house.models = vec![Model::new("house-1")];
    let mut user = in_settings("Models", with_providers([house]), cx).await;
    user.click("house-1, house-1");
    user.click("Add an option");
    user.click("Reasoning effort");
    let option = &kept(&user)[0].models[0].options[0];
    let known = presets().remove(0).options.remove(0);
    assert_eq!(*option, known);
}

#[gpui_kit::test]
async fn a_model_the_provider_does_not_list_can_be_added(cx: &mut TestAppContext) {
    let mock = MockApi::start();
    let listed = (1..=60).map(|n| mock_api::Model::new(format!("house-{n}")));
    mock.offer(listed.collect::<Vec<_>>());
    let mut user = in_settings("Models", with_providers([mocked(&mock)]), cx).await;
    user.click("Add models of House");
    user.wait_to_see("Add house-1");
    assert!(!user.sees("Add house-60"));
    user.click("Show 10 more");
    assert!(user.sees("Add house-60"));
    user.fill("Name or id of a model", "house-60");
    assert!(!user.sees("Add house-1"));
    user.press("enter");
    user.fill("Name or id of a model", "secret-preview");
    user.press("enter");
    user.press("enter");
    let ids: Vec<_> = (kept(&user)[0].models.iter())
        .map(|model| model.id.clone())
        .collect();
    assert_eq!(ids, ["house-60", "secret-preview"]);
}

#[gpui_kit::test]
async fn a_failed_call_is_reported_at_the_field_that_is_wrong(cx: &mut TestAppContext) {
    let mock = MockApi::start();
    let mut house = mocked(&mock);
    house.timeout = 1.try_into().unwrap();
    house.models = vec![Model::new("house-1")];
    house.models[0].options = presets()[4].options.clone();
    house.models[0].options[0].spec.default = Some(OptionValue::Text("low".into()));
    let mut user = in_settings("Models", with_providers([house]), cx).await;

    /// The words stand by the test, and once more beneath the field.
    fn blamed(user: &mut User, field: &str, words: &str) {
        user.wait(|user| {
            let alerts = user.names(Role::Alert);
            alerts.iter().filter(|it| it.starts_with(words)).count() == 2
        });
        let field = user.find(field).bounds();
        let beneath = user.see(|window| {
            use gpui_kit::test::TestQueryExt as _;
            let alerts = window.find_all_by_role(Role::Alert);
            alerts.iter().any(|alert| {
                let top = alert.bounds().top();
                top >= field.top() && top < field.bottom() + gpui_kit::px(20.)
            })
        });
        assert!(beneath, "{words}");
    }

    // At the model
    user.click("house-1, house-1, 2 options");
    mock.offer([mock_api::Model::new("house-2")]);
    mock.plain.push(Failure::new(404, "No house-1 here"));
    user.click("Test");
    blamed(
        &mut user,
        "Id",
        "The provider has no such model: No house-1 here",
    );

    // At the provider
    mock.plain.push(Failure::new(401, "Who are you?"));
    user.click("Test");
    user.wait_to_see("The key was refused: Who are you?");
    user.click("Look at House");
    blamed(&mut user, "Where it comes from", "The key was refused");
    let test = "Test with house-1";
    mock.plain.push(Answer::new().hold("never").text("ok"));
    user.click(test);
    blamed(
        &mut user,
        "Time limit",
        "There was no answer within one second",
    );
    // A server that is not there
    let gone = TcpListener::bind("127.0.0.1:0").unwrap().local_addr();
    let gone = gone.unwrap();
    user.click("Another");
    user.fill("Address of the proxy", &format!("http://{gone}"));
    user.click(test);
    blamed(&mut user, "Address of the proxy", "The proxy ");
    user.click("None");
    user.fill("Address", &format!("http://{gone}/v1"));
    user.click(test);
    blamed(&mut user, "Address", "Cannot reach 127.0.0.1");

    // At the model again, in words the mock server does not know
    let objection = json!({ "error": {
        "message": "Unsupported value", "type": "invalid_request_error",
        "param": "reasoning_effort", "code": "unsupported_value"
    } });
    let half = json!({ "choices": [{ "message": { "content": "o" }, "finish_reason": "length" }] });
    for (status, answer, field, words) in [
        (
            "400 Bad Request",
            objection,
            "Reasoning effort",
            "The provider refused",
        ),
        ("200 OK", half, "Output limit", "The answer was cut off"),
    ] {
        let url = answer_once(status, "", &answer.to_string());
        user.fill("Address", &format!("{url}/v1"));
        user.click("house-1, house-1, 2 options");
        user.click("Test");
        blamed(&mut user, field, words);
        user.click("Back to House");
    }
    user.click("house-1, house-1, 2 options");
    // A change makes the old answer worthless.
    user.fill("Output limit", "64K");
    assert_eq!(user.names(Role::Alert), [""; 0]);
}

#[gpui_kit::test]
async fn a_call_that_takes_long_can_be_stopped(cx: &mut TestAppContext) {
    let mock = MockApi::start();
    let mut house = mocked(&mock);
    house.models = vec![Model::new("house-1")];
    let mut user = in_settings("Models", with_providers([house]), cx).await;
    user.click("house-1, house-1");
    mock.plain.push(Answer::new().hold("never").text("ok"));
    user.click("Test");
    mock.plain.wait_for(1);
    user.click("Stop");
    assert!(user.sees("Test"));
    assert_eq!(user.names(Role::Alert), [""; 0]);
}

// Helpers

#[gpui_kit::test]
async fn a_helper_is_nobody_an_agent_or_a_model_with_its_options(cx: &mut TestAppContext) {
    let mut house = provider(1, "House");
    house.models = vec![Model::new("house-1"), Model::new("house-2")];
    house.models[1].options = presets()[4].options.clone();
    let mut user = in_settings("Helpers", with_providers([house]), cx).await;
    let runner = |user: &User, helper| {
        let kept = user.kept(Settings::NAME).expect("something was kept");
        let settings = serde_json::from_value::<Settings>(kept).unwrap();
        settings.helpers.runner(helper)
    };
    user.click_in("Commit messages", "Off");
    assert_eq!(runner(&user, Helper::CommitMessage), Runner::Rule);
    user.click_in("Run summaries", "An agent");
    assert_eq!(runner(&user, Helper::RunSummary), Runner::Agent(None));

    // Half a choice is none.
    user.click_in("Titles", "A model");
    assert_eq!(runner(&user, Helper::Title), Runner::Rule);
    user.click("Model");
    user.click("house-2  ·  House");
    let mut expected = BTreeMap::new();
    let model = |options| Runner::Model {
        provider: Uuid::from_u128(1).into(),
        model: "house-2".into(),
        options,
    };
    assert_eq!(runner(&user, Helper::Title), model(expected.clone()));
    user.fill("Temperature", "0.5");
    expected.insert("temperature".into(), OptionValue::Number(0.5));
    assert_eq!(runner(&user, Helper::Title), model(expected.clone()));
    user.fill("Temperature", "");
    assert_eq!(runner(&user, Helper::Title), model(BTreeMap::new()));
}

#[gpui_kit::test]
async fn every_helper_has_a_model_of_its_own(cx: &mut TestAppContext) {
    let mut house = provider(1, "House");
    house.models = ["house-1", "house-2", "house-3"].map(Model::new).into();
    for model in &mut house.models {
        model.options = presets()[4].options.clone();
    }
    let by = |model: &str, temperature| Runner::Model {
        provider: Uuid::from_u128(1).into(),
        model: model.into(),
        options: [("temperature".into(), OptionValue::Number(temperature))].into(),
    };
    let mut settings = with_providers([house]);
    settings.helpers.set(Helper::Title, by("house-1", 0.1));
    settings.helpers.set(Helper::RunSummary, by("house-2", 0.9));
    let mut user = in_settings("Helpers", settings, cx).await;
    let runners = |user: &User| {
        let kept = user.kept(Settings::NAME).expect("something was kept");
        let helpers = serde_json::from_value::<Settings>(kept).unwrap().helpers;
        [Helper::Title, Helper::RunSummary].map(|helper| helpers.runner(helper))
    };
    user.click_in("Titles", "Temperature");
    user.press("ctrl-a");
    user.type_in("0.5");
    assert_eq!(runners(&user), [by("house-1", 0.5), by("house-2", 0.9)]);
    user.click_in("Titles", "Model");
    user.click("house-3  ·  House");
    assert_eq!(runners(&user), [by("house-3", 0.5), by("house-2", 0.9)]);
}

#[gpui_kit::test]
async fn a_helper_can_be_a_certain_agent_with_a_model_of_its_own(cx: &mut TestAppContext) {
    let mut user = in_settings("Helpers", Settings::default(), cx).await;
    let runner = |user: &User| {
        let kept = user.kept(Settings::NAME).expect("something was kept");
        let settings = serde_json::from_value::<Settings>(kept).unwrap();
        settings.helpers.runner(Helper::RunSummary)
    };
    user.click_in("Run summaries", "An agent");
    assert_eq!(runner(&user), Runner::Agent(None));
    user.click_in("Run summaries", "Default agent");
    user.click("Claude Code");
    let mut choice = AgentChoice {
        agent: AgentId("claude".into()),
        selection: Selection::default(),
    };
    assert_eq!(runner(&user), Runner::Agent(Some(choice.clone())));
    user.click_in("Run summaries", "Model");
    user.click("Haiku");
    choice.selection.model = Some("haiku".into());
    assert_eq!(runner(&user), Runner::Agent(Some(choice)));
}

#[gpui_kit::test]
async fn a_helper_whose_model_was_removed_says_so(cx: &mut TestAppContext) {
    let mut settings = with_providers([provider(1, "House")]);
    let gone = Runner::Model {
        provider: Uuid::from_u128(1).into(),
        model: "house-1".into(),
        options: BTreeMap::new(),
    };
    settings.helpers.set(Helper::Title, gone);
    let mut user = in_settings("Helpers", settings, cx).await;
    assert_eq!(
        user.names(Role::Alert),
        ["The model chosen here has been removed. Choose another one."]
    );
    user.click("Add a model first");
    assert!(user.sees("Add models of House"));
}

// Search

#[gpui_kit::test]
async fn any_setting_is_found_by_a_few_letters_in_either_language(cx: &mut TestAppContext) {
    let mut house = provider(1, "House");
    house.models = vec![Model::new("house-1"), Model::new("cottage-1")];
    let mut user = in_settings("Look and language", with_providers([house]), cx).await;
    for (words, found, there) in [
        ("commit", "Commit messages", "Titles"),
        ("colour", "Theme", "How Mia looks"),
        ("cotta", "cottage-1", "What Mia sends"),
        ("house", "House", "How Mia reaches this provider"),
        ("proxy", "Providers", "Add a provider"),
    ] {
        user.fill("Search the settings", words);
        let first = user.see(|window| {
            use gpui_kit::test::TestQueryExt as _;
            let rows = window.find_all_by_role(Role::Button);
            let mut names = rows.iter().filter_map(|it| it.label().map(str::to_owned));
            names.find(|name| name.contains("Settings  ·  ") || name.ends_with(", Settings"))
        });
        let first = first.expect("something was found");
        assert!(first.starts_with(found), "{words}: {first}");
        user.press("enter");
        assert!(user.sees(there), "{words}");
    }
    user.fill("Search the settings", "zzz");
    assert!(user.sees("No setting goes by that name"));
    user.press("escape");
    assert!(user.sees("Add a provider"));

    // Whoever goes elsewhere no longer searches.
    user.fill("Search the settings", "zzz");
    user.click("Limits");
    assert!(user.sees("Among bots"));
    user.fill("Search the settings", "zzz");
    user.press("ctrl-k");
    user.type_in("cottage");
    user.press("enter");
    assert!(user.sees("What Mia sends"));

    // In another language, both its own words and the English ones find the setting.
    user.cx
        .update(|cx| mia_ui::choose_language(Some(mia_ui::Language::ZH_HANS), cx));
    for (words, found) in [("深色", "主题"), ("commit", "提交说明")] {
        user.fill("搜索设置", words);
        let first = user.see(|window| {
            use gpui_kit::test::TestQueryExt as _;
            let rows = window.find_all_by_role(Role::Button);
            let mut names = rows.iter().filter_map(|it| it.label().map(str::to_owned));
            names.find(|name| name.contains("设置  ·  ") || name.ends_with("，设置"))
        });
        let first = first.expect("something was found");
        assert!(first.starts_with(found), "{words}: {first}");
    }
}

#[gpui_kit::test]
async fn the_palette_leads_to_any_setting(cx: &mut TestAppContext) {
    let mut house = provider(1, "House");
    house.models = vec![Model::new("cottage-1")];
    let mut user = in_settings("Look and language", with_providers([house]), cx).await;
    user.press("ctrl-1 ctrl-k");
    user.type_in("cottage");
    user.press("enter");
    assert!(user.sees("What Mia sends"));
}

// Limits

#[gpui_kit::test]
async fn limits_take_effect_at_once_and_go_back_to_the_usual_when_emptied(cx: &mut TestAppContext) {
    let mut user = in_settings("Limits", Settings::default(), cx).await;
    let limits = |user: &User| {
        let kept = user.kept(Limits::NAME).expect("something was kept");
        serde_json::from_value::<Limits>(kept).unwrap()
    };
    user.fill("Sessions at once", "9");
    user.fill("Minutes", "10");
    user.fill("The same words again", "0");
    user.fill("Runs of an automation", "5");
    user.fill("What a bot uses in a day", "500K");
    user.fill("Waiting for a reply", "2");
    let mut expected = Limits {
        sessions: Some(9),
        runs_a_day: Some(5),
        pair_window: SignedDuration::from_mins(10),
        repeat_window: SignedDuration::ZERO,
        tokens_per_day: Some(500_000),
        reply_within: Some(SignedDuration::from_hours(2)),
        ..Limits::default()
    };
    assert_eq!(limits(&user), expected);

    user.fill("Messages in a row", "0");
    user.press("enter");
    let problem = "This must be a whole number from 1 to 10,000";
    assert_eq!(user.names(Role::Alert), [problem]);
    assert_eq!(limits(&user), expected, "a wrong value has no effect");

    user.fill("Sessions at once", "");
    user.fill("What a bot uses in a day", "");
    expected.sessions = Limits::default().sessions;
    expected.tokens_per_day = None;
    assert_eq!(limits(&user), expected);
}

// Agents

fn agent_settings(user: &User) -> AgentSettings {
    let kept = user.kept(AgentSettings::NAME).expect("something was kept");
    serde_json::from_value(kept).unwrap()
}

const CLAUDE: &str = "Claude Code, 2.1.357  ·  /usr/bin/claude, Ready";

#[gpui_kit::test]
async fn a_mission_goes_as_far_as_the_user_lets_it(cx: &mut TestAppContext) {
    let mut user = in_settings("Limits", Settings::default(), cx).await;
    let missions = |user: &User| {
        let kept = user.kept(MissionSettings::NAME);
        serde_json::from_value::<MissionSettings>(kept.expect("something was kept")).unwrap()
    };
    user.fill("Members at once", "2");
    user.fill("Turns of all members", "50");
    user.fill("What a mission uses", "2M");
    user.fill("How long it goes on", "3");
    let limits = MissionLimits {
        members: Some(2),
        turns: Some(50),
        tokens: Some(2_000_000),
        time: Some(SignedDuration::from_hours(3)),
    };
    assert_eq!(missions(&user).limits, limits);

    user.fill("Members at once", "0");
    user.press("enter");
    let problem = "This must be a whole number from 1 to 64";
    assert_eq!(user.names(Role::Alert), [problem]);
    assert_eq!(missions(&user).limits, limits, "nonsense changes nothing");

    for name in [
        "Members at once",
        "Turns of all members",
        "What a mission uses",
        "How long it goes on",
    ] {
        user.fill(name, "");
    }
    assert_eq!(
        missions(&user).limits,
        MissionLimits {
            tokens: None,
            ..MissionLimits::default()
        }
    );
}

#[gpui_kit::test]
async fn an_agent_that_is_missing_leads_to_its_own_guide(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", Settings::default(), cx).await;
    assert!(user.sees(CLAUDE));
    user.click("Pi, pi, Not installed");
    user.click("How to install it");
    let guide = user.cx.opened_url();
    assert_eq!(guide.as_deref(), Some("https://example.com/pi"));

    let installed = Installation {
        program: "/usr/bin/pi".into(),
        version: Some(Version(1, 11, 0)),
    };
    user.backstage.agents.borrow_mut()[2].found = Ok(installed);
    user.click("Look again");
    assert!(user.sees("1.11.0  ·  /usr/bin/pi"));
}

#[gpui_kit::test]
async fn what_is_usual_for_an_agent_is_kept_at_once(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", Settings::default(), cx).await;
    user.click("First installed");
    user.click("Codex");
    user.click_in("Shown as", "Terminal");
    let claude = AgentId("claude".into());
    let mut expected = AgentSettings {
        mode: Mode::Terminal,
        default: Some(AgentId("codex".into())),
        ..AgentSettings::default()
    };
    assert_eq!(agent_settings(&user), expected);

    user.click(CLAUDE);
    user.click_in("Shown as", "Chat");
    user.click("Model");
    user.click("Sonnet");
    user.click("Edits files freely, Asks only before it runs a command");
    let preferences = AgentPreferences {
        mode: Some(Mode::Chat),
        permission: PermissionMode::AcceptEdits,
        selection: Selection {
            model: Some("sonnet".into()),
            ..Selection::default()
        },
        ..AgentPreferences::default()
    };
    expected.agents.insert(claude, preferences);
    assert_eq!(agent_settings(&user), expected);
}

#[gpui_kit::test]
async fn a_program_is_named_by_its_whole_path(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", Settings::default(), cx).await;
    user.click(CLAUDE);
    user.fill("Path", "bin/claude");
    user.press("enter");
    let problem = "Write the whole path, beginning with /";
    assert_eq!(user.names(Role::Alert), [problem]);
    assert_eq!(user.kept(AgentSettings::NAME), None);

    let missing = Obstacle::NotInstalled("/opt/claude".into());
    user.backstage.agents.borrow_mut()[0].found = Err(missing);
    user.fill("Path", "/opt/claude");
    let claude = AgentId("claude".into());
    let program = |user: &User| {
        let agents = agent_settings(user).agents;
        agents.get(&claude).and_then(|it| it.program.clone())
    };
    assert_eq!(program(&user), Some("/opt/claude".into()));
    // The user may still be typing.
    assert!(user.sees("Looking for it…"));
    user.pause();
    assert!(user.sees("There is no program at this path"));
    user.fill("Path", "");
    assert_eq!(program(&user), None);
}

#[gpui_kit::test]
async fn any_program_can_be_added_as_an_agent(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", Settings::default(), cx).await;
    user.click("Add an agent");
    user.click("Add");
    assert_eq!(user.names(Role::Alert), ["Fill this in"; 2]);
    user.fill("Name", "Claude Code");
    user.fill("Program", "bin/mine");
    user.click("Add");
    let problems = [
        "Something else has this name",
        "Write the whole path, beginning with /",
    ];
    assert_eq!(user.names(Role::Alert), problems);
    assert_eq!(user.kept(AgentSettings::NAME), None);

    user.fill("Name", "Mine");
    user.fill("Program", "mine");
    user.fill("Arguments", "acp\n--model=small one\n");
    user.click("Add");
    let custom = |user: &User| agent_settings(user).custom;
    let mut mine = CustomAgent {
        id: custom(&user)[0].id.clone(),
        name: "Mine".into(),
        program: "mine".into(),
        arguments: vec!["acp".into(), "--model=small one".into()],
        mode: Mode::Chat,
    };
    assert_eq!(custom(&user), [mine.clone()]);
    assert!(user.sees("Looking for it…"));
    user.pause();
    assert!(user.sees("It answers  ·  /usr/bin/mine"));
    assert!(user.sees("Asks first, Before it changes a file or runs a command"));

    user.click_in("Shown as", "Terminal");
    user.fill("Arguments", "");
    mine.mode = Mode::Terminal;
    mine.arguments.clear();
    assert_eq!(custom(&user), [mine]);
    user.pause();
    assert!(user.sees("/usr/bin/mine"));
    assert!(user.sees("Only the agent itself decides that"));

    user.click("Agents");
    assert!(user.sees("Mine, /usr/bin/mine, Ready"));
}

#[gpui_kit::test]
async fn an_added_agent_that_does_not_answer_says_so_and_can_be_removed(cx: &mut TestAppContext) {
    let mut user = in_settings("Agents", Settings::default(), cx).await;
    let refused = Refused::Agent(Obstacle::Refused("mine: unknown option".into()));
    user.backstage.added.borrow_mut().1 = Err(refused);
    user.click("Add an agent");
    user.fill("Name", "Mine");
    user.fill("Program", "mine");
    user.click("Add");
    user.pause();
    let [said] = &user.names(Role::Alert)[..] else {
        panic!("{}", user.everything());
    };
    assert!(said.contains("mine: unknown option"), "{said}");

    user.click("Agents");
    user.click("First installed");
    user.click("Mine");
    user.click("Mine, /usr/bin/mine, Ready");
    user.click("Remove Mine…");
    user.click("Remove Mine");
    user.wait_to_see("Add an agent");
    assert_eq!(agent_settings(&user), AgentSettings::default());
    assert!(!user.sees("Mine, /usr/bin/mine, Ready"));
}

#[gpui_kit::test]
async fn a_secret_variable_goes_to_the_keyring_and_a_plain_one_to_the_settings(
    cx: &mut TestAppContext,
) {
    let mut user = in_settings("Agents", Settings::default(), cx).await;
    user.click(CLAUDE);
    user.fill("Variable", "2 fast");
    user.click("Add the variable");
    let problem = "Use letters, digits and _, and no digit first";
    assert_eq!(user.names(Role::Alert), [problem]);

    let claude = AgentId("claude".into());
    let environment = |user: &User| agent_settings(user).agents[&claude].environment.clone();
    user.fill("Variable", "TOKEN");
    user.fill("Value", KEY);
    assert!(!reveals_the_key(&user.everything()));
    user.click("Add the variable");
    user.wait_to_see("In the system keyring");
    assert!(!reveals_the_key(&user.everything()));
    assert_eq!(environment(&user)["TOKEN"], Variable::Secret);
    let stored = |user: &User| {
        user.backstage
            .secrets
            .borrow()
            .variables
            .get(&(claude.clone(), "TOKEN".into()))
            .cloned()
    };
    assert_eq!(stored(&user).as_deref(), Some(KEY));

    user.click("Keep the value secret");
    user.fill("Variable", "PLACE");
    user.fill("Value", "over there");
    user.press("enter");
    assert!(user.sees("over there"));
    let place = Variable::Text("over there".into());
    assert_eq!(environment(&user)["PLACE"], place);

    user.click("Remove TOKEN");
    assert!(!environment(&user).contains_key("TOKEN"));
    user.wait(|user| stored(user).is_none());
}

#[gpui_kit::test]
async fn entering_a_secret_variable_again_under_the_same_name_makes_the_agent_ready_at_once(
    cx: &mut TestAppContext,
) {
    let claude = AgentId("claude".into());
    let mut agents = AgentSettings::default();
    let mut preferences = AgentPreferences::default();
    preferences
        .environment
        .insert("TOKEN".into(), Variable::Secret);
    agents.agents.insert(claude.clone(), preferences);
    let mut workbench = Workbench::default();
    workbench
        .settings
        .insert("window".into(), json!({ "language": "English" }));
    workbench.settings.insert(
        AgentSettings::NAME.into(),
        serde_json::to_value(agents).unwrap(),
    );

    let backstage = sample::Backstage::default();
    backstage
        .secrets
        .borrow_mut()
        .needed_variables
        .insert(claude, vec!["TOKEN".into()]);
    let mut user = User::with(Ok(std::sync::Arc::new(workbench)), backstage, cx).await;
    user.resize(1400., 4000.);
    user.press("ctrl-,");
    user.click("Agents");
    user.click("Claude Code, The value of TOKEN is no longer in the keyring, Cannot be used");
    assert!(user.sees("The value of TOKEN is no longer in the keyring"));

    // Entering TOKEN again under the same name refreshes the agent without pressing "Look again".
    user.fill("Variable", "TOKEN");
    user.fill("Value", KEY);
    user.click("Add the variable");
    user.wait_to_see("2.1.357  ·  /usr/bin/claude");
    assert!(!user.sees("The value of TOKEN is no longer in the keyring"));
    assert!(!reveals_the_key(&user.everything()));
}

// The browser

/// mia looks for a browser again when anything about it is set.
fn now_finds(found: Result<Program, NoBrowser>, user: &mut User) {
    user.backstage.browser.finds(found);
    let mut workbench = user.workbench();
    let settings = json!(BrowserSettings::default());
    (workbench.settings).insert(BrowserSettings::NAME.into(), settings);
    user.show(Ok(workbench));
}

fn browser_settings(user: &User) -> BrowserSettings {
    let kept = user.kept(BrowserSettings::NAME);
    serde_json::from_value(kept.expect("something was kept")).unwrap()
}

#[gpui_kit::test]
async fn logins_last_in_the_projects_that_the_user_chooses(cx: &mut TestAppContext) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.resize(1400., 4000.);
    user.press("ctrl-,");
    user.click("Browser");
    user.click("Keep logins in stream-kit");
    let expected = ProjectCommand::KeepLogins {
        project: sample::id(2),
        keep: true,
    };
    assert_eq!(user.asked(), [expected.into()]);
}

#[gpui_kit::test]
async fn the_page_of_the_browser_says_which_one_it_is(cx: &mut TestAppContext) {
    let mut user = in_settings("Browser", Settings::default(), cx).await;
    assert!(user.sees("Installed on this machine"));
    assert!(user.sees("/usr/bin/google-chrome-stable"));
    assert!(!user.sees("Look for one"), "the system keeps it up to date");

    user.click("Choose a browser…");
    (user.cx).simulate_path_prompt_response(|_| Some(vec!["/opt/chrome".into()]));
    user.cx.run_until_parked();
    let chosen = browser_settings(&user).program;
    assert_eq!(chosen, Some("/opt/chrome".into()));

    let gone = NoBrowser::ChosenMissing("/opt/chrome".into());
    now_finds(Err(gone), &mut user);
    assert!(user.sees("The browser you have chosen is gone"));
    user.click("Let Mia find one");
    assert_eq!(browser_settings(&user).program, None);
}

#[gpui_kit::test]
async fn a_browser_is_downloaded_when_there_is_none(cx: &mut TestAppContext) {
    let mut user = in_settings("Browser", Settings::default(), cx).await;
    assert!(!user.sees("Download Chrome for Testing"), "there is one");
    let missing = NoBrowser::NotFound {
        looked_for: vec!["google-chrome".into(), "chromium".into()],
    };
    now_finds(Err(missing), &mut user);
    assert!(user.sees("No browser found") && user.sees("chromium"));

    let browser = user.backstage.browser.clone();
    user.click("Download Chrome for Testing");
    let part = Fetched::Part {
        bytes: 52_000_000,
        total: 208_000_000,
    };
    assert!(browser.fetches(part.clone()));
    user.cx.run_until_parked();
    assert!(user.sees("52 of 208 MB"));
    user.click("Cancel");
    assert!(!browser.fetches(part), "nobody waits for it");

    user.click("Download Chrome for Testing");
    let full = DownloadError::Storage("no space left".into());
    browser.fetches(Fetched::Done(Err(full)));
    user.cx.run_until_parked();
    assert_eq!(
        user.names(Role::Alert),
        ["The download could not be stored: no space left"]
    );

    user.click("Download Chrome for Testing");
    let program = sample::downloaded("150.0");
    browser.finds(Ok(program.clone()));
    browser.fetches(Fetched::Done(Ok(program)));
    user.cx.run_until_parked();
    assert!(user.sees("Chrome for Testing 150.0, downloaded by Mia"));
    assert_eq!(user.names(Role::Alert), [""; 0]);
}

#[gpui_kit::test]
async fn a_newer_version_of_the_browser_is_downloaded(cx: &mut TestAppContext) {
    let mut user = in_settings("Look and language", Settings::default(), cx).await;
    let browser = user.backstage.browser.clone();
    now_finds(Ok(sample::downloaded("150.0")), &mut user);
    user.click("Browser");
    user.click("Look for one");
    assert!(user.sees("This is the newest"));

    let reason = "no route to host";
    browser.offers(Err(DownloadError::Unreachable(reason.into())));
    user.click("Look for one");
    assert_eq!(user.names(Role::Alert).len(), 1);
    assert!(user.names(Role::Alert)[0].contains(reason));
    assert!(!user.sees("This is the newest"));

    browser.offers(Ok(Some("151.0".into())));
    user.click("Look for one");
    user.click("Download 151.0");
    let part = Fetched::Part {
        bytes: 52_000_000,
        total: 208_000_000,
    };
    assert!(browser.fetches(part));
    user.cx.run_until_parked();
    assert!(user.sees("52 of 208 MB"));
    assert!(!user.sees("Download 151.0"));
    browser.finds(Ok(sample::downloaded("151.0")));
    browser.fetches(Fetched::Done(Ok(sample::downloaded("151.0"))));
    user.cx.run_until_parked();
    assert!(user.sees("/home/you/.local/share/mia/browser/151.0/chrome"));
    assert!(user.sees("Look for one"));
}

#[gpui_kit::test]
async fn a_browser_can_come_from_a_mirror_that_nobody_can_listen_in_on(cx: &mut TestAppContext) {
    let mut user = in_settings("Browser", Settings::default(), cx).await;
    for wrong in ["http://mirror.example/versions.json", "https://", "mirror"] {
        user.fill("Mirror", wrong);
        user.press("enter");
        let [problem] = &user.names(Role::Alert)[..] else {
            panic!("{wrong} is taken");
        };
        assert!(problem.starts_with("Write an address that begins with https://."));
        assert_eq!(user.kept(BrowserSettings::NAME), None);
    }
    user.fill("Mirror", "https://mirror.example/versions.json");
    assert_eq!(user.names(Role::Alert), [""; 0]);
    assert_eq!(
        browser_settings(&user).mirror.as_deref(),
        Some("https://mirror.example/versions.json")
    );
    user.fill("Mirror", "");
    assert_eq!(browser_settings(&user), BrowserSettings::default());
}

// The user

fn user_settings(user: &User) -> UserSettings {
    let kept = user.kept(UserSettings::NAME);
    serde_json::from_value(kept.expect("something was kept")).unwrap()
}

#[gpui_kit::test]
async fn the_user_has_a_name_and_a_picture(cx: &mut TestAppContext) {
    let mut user = in_settings("Name and picture", Settings::default(), cx).await;
    assert!(user.sees("/home/you/.local/share/mia"));
    user.fill("Name", "Lin");
    assert_eq!(user_settings(&user).name.as_deref(), Some("Lin"));

    let folder = tempfile::tempdir().unwrap();
    let letter = folder.path().join("letter.txt");
    fs::write(&letter, "Dear Lin").unwrap();
    user.click("Choose a picture…");
    (user.cx).simulate_path_prompt_response(|_| Some(vec![letter]));
    let problem = "This is no picture that Mia knows. Take a PNG, JPEG or WebP.";
    user.wait(|user| user.names(Role::Alert) == [problem]);
    assert_eq!(user_settings(&user).picture, None);

    let photograph = folder.path().join("me.png");
    let grey = image::Rgb([90, 90, 90]);
    let image = image::RgbImage::from_pixel(400, 300, grey);
    image.save(&photograph).unwrap();
    user.click("Choose a picture…");
    (user.cx).simulate_path_prompt_response(|_| Some(vec![photograph]));
    user.wait_to_see("Remove the picture");
    let id = user_settings(&user).picture.unwrap();
    let kept = user.kept_pictures();
    let (_, kept) = kept.iter().find(|(kept, _)| *kept == id).unwrap();
    let kept = image::load_from_memory(kept.content()).unwrap();
    assert_eq!((kept.width(), kept.height()), (300, 300));
    assert_eq!(user.names(Role::Alert), [""; 0]);
    assert_eq!(user_settings(&user).name.as_deref(), Some("Lin"));

    user.click("Remove the picture");
    assert_eq!(user_settings(&user).picture, None);
    user.fill("Name", "");
    assert_eq!(user_settings(&user), UserSettings::default());
}

// Notifications

#[gpui_kit::test]
async fn the_user_says_what_the_desktop_calls_them_for(cx: &mut TestAppContext) {
    let mut user = in_settings("Notifications", Settings::default(), cx).await;
    let kept = |user: &User| {
        let kept = user.kept(NoticeSettings::NAME).expect("it was kept");
        serde_json::from_value::<NoticeSettings>(kept).unwrap()
    };
    user.click("Finished work");
    let without_changes = NoticeSettings {
        changes: false,
        ..NoticeSettings::default()
    };
    assert_eq!(kept(&user), without_changes);
    user.click("Finished work");
    assert_eq!(kept(&user), NoticeSettings::default());
}

// Keys

#[gpui_kit::test]
async fn a_shortcut_gets_the_keys_that_the_user_presses(cx: &mut TestAppContext) {
    let mut user = in_settings("Keys", Settings::default(), cx).await;
    let searches_with = |keys: &str, user: &mut User| {
        user.press(keys);
        let is_open = user.sees("New bot, Go to");
        if is_open {
            user.press("escape");
        }
        is_open
    };
    assert!(searches_with("ctrl-k", &mut user));

    user.click("Search and commands, Keys: Ctrl K");
    assert!(user.sees("Search and commands, Keys: Press the keys…"));
    user.press("ctrl-j");
    assert!(user.sees("Search and commands, Keys: Ctrl J"));
    assert!(!searches_with("ctrl-k", &mut user), "nobody has them now");
    assert!(searches_with("ctrl-j", &mut user));

    // Keys that mean something already stay what they are.
    for (keys, problem) in [
        ("ctrl-q", "These keys belong to “Quit Mia” already"),
        (
            "j",
            "These keys would write something. Hold Ctrl, Alt or Super with them.",
        ),
        ("ctrl-2", "Ctrl with a number leads to a bot"),
        (
            "ctrl-c",
            "These keys do something in texts, lists, pages or terminals already",
        ),
    ] {
        user.click("Search and commands, Keys: Ctrl J");
        user.press(keys);
        assert_eq!(user.names(Role::Alert), [problem]);
        assert!(user.sees("Search and commands, Keys: Ctrl J"));
    }

    user.click("Search and commands, Keys: Ctrl J");
    user.press("escape");
    assert!(user.sees("Search and commands, Keys: Ctrl J"));
    assert_eq!(user.names(Role::Alert), [""; 0]);

    user.pause();
    let kept = &user.kept("window").unwrap()["keys"];
    let expected = json!({"Search": {"short": "ctrl-j", "anywhere": "ctrl-shift-k"}});
    assert_eq!(*kept, expected);

    user.click("Usual keys for Search and commands");
    assert!(searches_with("ctrl-k", &mut user));
}

#[gpui_kit::test]
async fn a_shortcut_can_do_without_keys(cx: &mut TestAppContext) {
    let mut user = in_settings("Keys", Settings::default(), cx).await;
    user.click("Side panel, Also in a terminal: Ctrl Shift B");
    user.press("backspace");
    assert!(user.sees("Side panel, Also in a terminal: None"));
}

#[gpui_kit::test]
async fn chosen_keys_are_there_when_the_window_opens_again(cx: &mut TestAppContext) {
    let keys = json!({"Settings": {"short": "f9", "anywhere": null}});
    let memory = json!({"language": "English", "keys": keys});
    let mut user = User::who_remembers(memory, Workbench::default(), cx).await;
    user.press("ctrl-,");
    assert!(!user.sees("Look and language"));
    user.press("f9");
    assert!(user.sees("Look and language"));
}

/// Someone who sets up these teams, with Celia, Rowan and others as bots.
async fn with_teams<'a>(teams: &TeamSettings, cx: &'a mut TestAppContext) -> User<'a> {
    let mut workbench = sample::workbench(Language::EN);
    let value = serde_json::to_value(teams).unwrap();
    workbench.settings.insert(TeamSettings::NAME.into(), value);
    // Whoever is at a limit, or has news, is not what this is about.
    workbench.sessions.clear();
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 2000.);
    user.press("ctrl-,");
    user.click("Teams");
    user
}

fn kept_teams(user: &User) -> TeamSettings {
    let kept = user.kept(TeamSettings::NAME).expect("something was kept");
    serde_json::from_value(kept).unwrap()
}

fn runs(agent: &str, effort: Option<&str>) -> Who {
    let effort = effort.map(|it| ("effort".into(), OptionValue::Text(it.into())));
    Who::Agent(AgentChoice {
        agent: AgentId(agent.into()),
        selection: Selection {
            model: None,
            options: effort.into_iter().collect(),
        },
    })
}

fn team(n: u128, name: &str, rows: Vec<TeamRow>) -> Team {
    Team {
        id: sample::id(n),
        name: name.into(),
        rows,
    }
}

fn build(entries: Vec<Who>) -> TeamRow {
    TeamRow {
        duty: Duty::Build,
        entries: entries.into_iter().map(Into::into).collect(),
        elsewhere: true,
    }
}

#[gpui_kit::test]
async fn the_first_team_says_who_builds_and_for_what(cx: &mut TestAppContext) {
    let mut user = with_teams(&TeamSettings::default(), cx).await;
    assert!(user.sees("No team yet"));
    user.click("New team");
    let teams = kept_teams(&user);
    assert_eq!(teams.teams[0].name, "Team 1");
    assert_eq!(
        (teams.teams[0].rows.len(), teams.usual),
        (0, Some(teams.teams[0].id))
    );

    user.click_in("Build", "As the bot");
    user.click_in("who", "Codex");
    user.click_in("effort", "high");
    user.fill("Good for", "hard parts");
    user.press("escape");
    user.wait_to_see("Codex, high, hard parts");
    let expected = TeamEntry {
        who: runs("codex", Some("high")),
        good_for: "hard parts".into(),
    };
    assert_eq!(kept_teams(&user).teams[0].rows[0].entries, [expected]);

    user.click("Codex, high, hard parts");
    user.click("Remove");
    assert_eq!(kept_teams(&user), teams, "it is as at the beginning");

    user.fill("Name of the team", "Every day");
    assert_eq!(kept_teams(&user).teams[0].name, "Every day");
}

#[gpui_kit::test]
async fn whoever_cannot_work_says_why_and_another_one_can_stand_in(cx: &mut TestAppContext) {
    let mut gone = runs("claude", None);
    if let Who::Agent(choice) = &mut gone {
        choice.selection.model = Some("ancient".into());
    }
    let otto = Who::Bot(sample::id(sample::OTTO));
    let row = build(vec![runs("pi", None), gone.clone(), otto.clone()]);
    let mut teams = TeamSettings::default();
    teams.add(team(1, "Every day", vec![row]));
    let mut user = with_teams(&teams, cx).await;
    for (nobody, why) in [
        ("Pi", "Not installed"),
        ("ancient", "The agent no longer has this model"),
        ("Otto", "Paused"),
    ] {
        user.wait_to_see(&format!("{nobody}, {why}"));
    }

    user.click_in("Build", "Add another one");
    user.click("Codex");
    user.click_in("Build", "Codex");
    user.click("Move forward");
    let entries = |user: &User| -> Vec<Who> {
        let row = kept_teams(user).teams.remove(0).rows.remove(0);
        row.entries.into_iter().map(|entry| entry.who).collect()
    };
    let expected = [runs("pi", None), gone, runs("codex", None), otto];
    assert_eq!(entries(&user), expected);
}

#[gpui_kit::test]
async fn an_agent_at_its_limit_says_when_it_can_go_on(cx: &mut TestAppContext) {
    let mut teams = TeamSettings::default();
    teams.add(team(1, "Every day", vec![build(vec![runs("codex", None)])]));
    let mut user = with_teams(&teams, cx).await;
    let mut workbench = user.workbench();
    let mut limited = {
        let role = mia_domain::Role::Direct;
        sample::session(9, role, "Exports", SessionState::Working, 1)
    };
    limited.agent.agent = AgentId("codex".into());
    let outcome = Outcome::Failed {
        reason: "Usage limit reached".into(),
        retry_at: Some(sample::ago(-60)),
    };
    limited.hear(Signal::Ended(outcome), sample::ago(1));
    workbench.sessions = vec![limited];
    user.show(Ok(workbench));
    let everything = user.everything();
    assert!(
        everything.contains("Codex, At its limit until "),
        "{everything}"
    );
}

#[gpui_kit::test]
async fn whoever_judges_rather_runs_elsewhere_unless_the_user_minds(cx: &mut TestAppContext) {
    let mut teams = TeamSettings::default();
    teams.add(team(1, "Every day", Vec::new()));
    let mut user = with_teams(&teams, cx).await;
    let elsewhere = user.names(Role::Switch);
    assert_eq!(
        elsewhere, ["Rather on another agent"; 3],
        "only for those who judge"
    );
    user.click_in("Review", "Rather on another agent");
    let row = TeamRow {
        elsewhere: false,
        ..TeamRow::as_the_bot(Duty::Review)
    };
    assert_eq!(kept_teams(&user).teams[0].rows, [row]);
    user.click_in("Review", "Rather on another agent");
    assert_eq!(kept_teams(&user), teams);
}

#[gpui_kit::test]
async fn a_bot_can_have_another_team_than_the_usual_one(cx: &mut TestAppContext) {
    let mut teams = TeamSettings::default();
    teams.add(team(1, "Every day", Vec::new()));
    teams.add(team(2, "Careful", Vec::new()));
    let mut user = with_teams(&teams, cx).await;
    user.click("Careful");
    user.click("Used by");
    user.click("Celia");
    assert_eq!(
        kept_teams(&user).bots,
        [(sample::id(sample::CELIA), sample::id(2))].into()
    );
    assert!(user.sees("Used by, Celia"));

    user.click("Copy");
    assert_eq!(kept_teams(&user).teams[2].name, "Careful (copy)");
    user.fill("Name of the team", "Careful");
    user.press("enter");
    assert_eq!(user.names(Role::Alert), ["Something else has this name"]);

    user.click("Careful");
    user.click("Make it the usual one");
    assert_eq!(kept_teams(&user).usual, Some(sample::id(2)));
    user.click("Remove Careful…");
    user.click("Remove Careful");
    let kept = kept_teams(&user);
    assert_eq!((kept.teams.len(), kept.usual), (2, Some(sample::id(1))));
}

#[gpui_kit::test]
async fn a_duty_of_the_users_own_is_there_in_every_team(cx: &mut TestAppContext) {
    let mut teams = TeamSettings::default();
    teams.add(team(1, "Every day", Vec::new()));
    let mut user = with_teams(&teams, cx).await;
    user.click("Add a duty");
    user.click("Add");
    assert_eq!(user.names(Role::Alert), ["Fill this in"; 2]);
    user.fill("Name", "Review");
    user.fill("Instructions", "Translate every new text.");
    user.click("Add");
    assert_eq!(user.names(Role::Alert), ["Something else has this name"]);
    user.fill("Name", "Translate");
    user.click("Judges, Says whether the work of others is good");
    user.click("Add");
    let kept = |user: &User| -> MissionSettings {
        serde_json::from_value(user.kept(MissionSettings::NAME).unwrap()).unwrap()
    };
    let settings = kept(&user);
    let duty = &settings.duties[0];
    assert_eq!(
        (&*duty.name, &*duty.text, duty.manner),
        ("Translate", "Translate every new text.", Manner::Judges)
    );
    assert_eq!(settings.limits, MissionLimits::default());

    user.click_in("Translate", "Rather on another agent");
    assert_eq!(kept_teams(&user).teams[0].rows.len(), 1);
    user.click("Edit Translate");
    user.click("Remove Translate…");
    user.click("Remove Translate");
    assert_eq!(kept(&user).duties, []);
    assert_eq!(kept_teams(&user), teams);
    assert!(user.sees("Rather on another agent"));
}

#[gpui_kit::test]
async fn creating_a_default_team_in_team_settings_opens_its_six_duty_table(
    cx: &mut TestAppContext,
) {
    let mut user = with_teams(&TeamSettings::default(), cx).await;
    assert!(user.sees("No team yet"));

    user.click("Create default team");
    user.wait(|user| user.kept(TeamSettings::NAME).is_some());

    let teams = kept_teams(&user);
    assert_eq!(teams.teams.len(), 1);
    assert_eq!(teams.teams[0].name, "Default team");
    assert_eq!(teams.usual, Some(teams.teams[0].id));
    assert_eq!(teams.teams[0].rows.len(), 6);

    let mut workbench = user.workbench();
    for cmd in user.asked() {
        if let Command::Bot(BotCommand::Create { bot, .. }) = cmd {
            workbench.bots.push(bot);
        }
    }
    workbench.settings.insert(
        TeamSettings::NAME.into(),
        serde_json::to_value(&teams).unwrap(),
    );
    user.show(Ok(workbench));
    assert_eq!(user.find("Name of the team").value(), Some("Default team"));

    // Clicking the header button creates and selects "Default team 2" while keeping usual.
    user.click("Create default team");
    user.wait(|user| kept_teams(user).teams.len() == 2);
    let teams_two = kept_teams(&user);
    assert_eq!(teams_two.teams[1].name, "Default team 2");
    assert_eq!(teams_two.usual, Some(teams.teams[0].id));
    assert_eq!(
        user.find("Name of the team").value(),
        Some("Default team 2")
    );
}

#[gpui_kit::test]
async fn other_computers_shows_warning_turns_on_pairs_and_turns_away_a_device(
    cx: &mut TestAppContext,
) {
    let mut user = User::of(sample::workbench(Language::EN), cx).await;
    user.backstage
        .remote
        .borrow_mut()
        .devices
        .push(PairedDevice {
            id: uuid::Uuid::from_u128(42).into(),
            name: "Laptop".into(),
            paired_at: jiff::Timestamp::now(),
            last_seen: Some(jiff::Timestamp::now()),
            connected: true,
        });
    user.click("Settings");
    user.click("Other computers");

    let text = user.everything();
    assert!(
        text.contains("Whoever has a paired device can do with this machine whatever you can"),
        "{text}"
    );
    assert!(text.contains("Turn on access above before pairing a device."));

    user.click("Allow paired devices");
    assert!(user.backstage.remote.borrow().enabled);
    assert!(user.everything().contains("198.51.100.12:7443"));

    user.click("Your own proxy on this machine");
    assert_eq!(user.backstage.remote.borrow().tls, RemoteTls::Proxy);
    assert!(user.everything().contains("127.0.0.1:7443"));

    user.click("Mia’s own certificate");
    assert_eq!(user.backstage.remote.borrow().tls, RemoteTls::Own);

    user.click("Pair a device");
    assert!(user.everything().contains("mia1-test-one-time-code"));

    assert!(user.everything().contains("Laptop"));
    user.click("Turn away");
    assert!(user.backstage.remote.borrow().devices.is_empty());
    assert!(user.everything().contains("No device is paired yet."));
}
