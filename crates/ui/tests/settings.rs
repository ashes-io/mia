//! What a user sets, and what comes of it.

extern crate gpui_kit as gpui;

#[path = "../../models/tests/common/desktop.rs"]
#[allow(dead_code, reason = "each test program uses a part of this")]
mod desktop;
#[allow(dead_code, reason = "each test program uses a part of this")]
mod sample;
mod user;

use std::fs;

use desktop::Desktop;
use gpui_kit::{
    Role, TestAppContext,
    component::{ActiveTheme as _, ThemeMode},
};
use mia_domain::Workbench;
use mia_models::{CallError, Cancel, KeySource, Protocol, Provider, Proxy, Settings};
use mia_store::{Change, Store};
use mock_api::MockApi;
use user::User;
use uuid::Uuid;

/// Someone who has come to this part of the settings, in a window with much room.
async fn in_settings<'a>(part: &str, settings: Settings, cx: &'a mut TestAppContext) -> User<'a> {
    // Keys are looked up and calls are made on threads of their own.
    cx.executor().allow_parking();
    let mut workbench = Workbench::default();
    let value = serde_json::to_value(settings).unwrap();
    workbench.settings.insert(Settings::NAME.into(), value);
    let mut user = User::of(workbench, cx).await;
    user.resize(1400., 1700.);
    user.press("ctrl-,");
    user.click(part);
    user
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
    let mut user = in_settings("General", Settings::default(), cx).await;
    user.click("Dark");
    assert_eq!(user.cx.read(|cx| cx.theme().mode), ThemeMode::Dark);
    user.click("简体中文");
    assert!(user.sees("mia 的外观和语言。"));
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
    assert!(user.sees("How mia reaches this provider."));

    user.click("Back to Providers");
    user.click("Ollama, OpenAI Chat Completions  ·  localhost:11434, No models");
    assert!(user.sees("How mia reaches this provider."));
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
            "Fill this in.",
            "The address must begin with http:// or https://, name a server and have no query."
        ]
    );
    user.fill("Name", "home");
    user.fill("Address", "http://10.0.0.7:8000/v1/");
    user.press("enter");
    assert_eq!(user.names(Role::Alert), ["Something else has this name."]);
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
        "The environment variable GATEWAY_KEY is not set, at least not for mia. If you have just \
         set it, start mia again; one that only a shell sets is missing when mia is started from \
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
    let whole = |max| format!("This must be a whole number from {max}.");
    let address =
        "The address must begin with http:// or https://, name a server and have no query.";
    for (field, value, problem, right) in [
        ("Name", "", "Fill this in.", "Home"),
        ("Name", "WORK", "Something else has this name.", "Home"),
        (
            "Address",
            "api.example.com",
            address,
            "https://api.example.com/v1",
        ),
        (
            "Address",
            "https://me:secret@api.example.com",
            "A password in the address would be stored as plain text; use the key instead.",
            "https://api.example.com/v1",
        ),
        ("Time limit", "0", &whole("1 to 3600"), "60"),
        ("Time limit", "soon", &whole("1 to 3600"), "60"),
        ("Retries", "11", &whole("0 to 10"), "2"),
        (
            "Address of the proxy",
            "localhost:port",
            "The proxy must look like http://host:port or socks5://host:port.",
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
            "The header Authorization would be stored as plain text; write {key} where the key belongs."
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
    assert!(user.sees("Remove Home from mia?"));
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
    user.click("Providers");
    assert!(!user.sees("Add a provider"));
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

#[test]
fn a_key_goes_to_the_keyring_and_can_be_seen_nowhere() {
    let desktop = Desktop::start();
    let printed = desktop.run("enter_a_key");
    assert!(!reveals_the_key(&printed), "{printed}");
}

#[gpui_kit::test]
#[ignore = "started by another test"]
async fn enter_a_key(cx: &mut TestAppContext) {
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
    kept.list_models(&Cancel::new()).unwrap();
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
    user.wait_to_see("Enter the key.");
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
    user.wait(|_| kept.check_key() == Err(CallError::MissingKey));
}

#[test]
fn a_new_provider_comes_with_its_key() {
    Desktop::start().run("add_a_provider_with_a_key");
}

#[gpui_kit::test]
#[ignore = "started by another test"]
async fn add_a_provider_with_a_key(cx: &mut TestAppContext) {
    let mock = MockApi::start();
    let mut user = in_settings("Providers", Settings::default(), cx).await;
    user.click("Add a provider");
    user.click("Another one");
    user.fill("Name", "Home");
    user.fill("Address", &format!("{}/v1", mock.url()));
    user.click("Add the provider");
    user.wait_to_see("Enter the key.");
    assert_eq!(user.kept(Settings::NAME), None);

    user.fill("Key", KEY);
    user.click("Add the provider");
    user.wait_to_see("How mia reaches this provider.");
    assert_eq!(kept(&user)[0].check_key(), Ok(()));
    user.wait_to_see("Stored in the system keyring");
}

#[test]
fn a_keyring_that_does_not_open_is_reported_at_the_key() {
    Desktop::locked().run("miss_the_keyring");
}

#[gpui_kit::test]
#[ignore = "started by another test"]
async fn miss_the_keyring(cx: &mut TestAppContext) {
    let mut home = provider(1, "Home");
    home.key = KeySource::Keyring;
    let mut user = in_settings("Providers", with_providers([home]), cx).await;
    user.click("Home, OpenAI Chat Completions  ·  api.example.com, No models");
    let complains = |user: &mut User| {
        let alerts = user.names(Role::Alert);
        alerts
            .iter()
            .any(|it| it.starts_with("The system keyring does not work"))
    };
    user.wait(complains);
}
