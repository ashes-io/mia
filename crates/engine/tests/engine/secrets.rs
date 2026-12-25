//! Secrets of agents and providers: kept in the keyring, effective at once, and written nowhere
//! else.

use std::collections::BTreeMap;

use mia_domain::*;
use mia_models::{
    CallError, Helper, KeySource, Model, Protocol, Provider, Proxy, Runner, Settings,
};
use mock_api::{Answer, Failure, MockApi};
use serde_json::json;

use crate::{agent::*, bench::*};

const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";
const NEXT_KEY: &str = "sk-RWRWRWRWRWRWRWRWRWRWRWRWRWRWRWRW";

fn reveals_any(text: &str) -> bool {
    text.contains("QZQZ") || text.contains("RWRW")
}

#[test]
fn a_secret_variable_is_entered_replaced_and_removed_and_counts_at_once() {
    let bench = Bench::new();
    let variables = json!({"PLACE": {"Text": "over there"}, "TOKEN": "Secret"});
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"agents": {SCRIPTED: {"environment": variables}}}),
    });
    let new = bench.new_session(bench.project("work", true));
    let session = new.id;
    bench.does(SessionCommand::Start(new));
    let missing = Obstacle::NoSecret("TOKEN".into());
    bench.sees_state(session, &SessionState::CannotStart(missing));

    let agent_id = |name: &str| AgentId(name.into());
    bench
        .engine
        .store_variable(agent_id(OTHER), "TOKEN".into(), Secret::new("other"))
        .wait()
        .unwrap();
    bench
        .engine
        .store_variable(agent_id(SCRIPTED), "TOKEN".into(), Secret::new(KEY))
        .wait()
        .unwrap();
    bench.does(SessionCommand::Resume(session));
    let first = bench.stage.enter();
    let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    assert_eq!(
        first.environment,
        [pair("PLACE", "over there"), pair("TOKEN", KEY)]
    );
    bench.sees_state(session, &SessionState::Idle(None));

    // Replacing a secret under the same name restarts an idle session with the new value at once.
    bench
        .engine
        .store_variable(agent_id(SCRIPTED), "TOKEN".into(), Secret::new(NEXT_KEY))
        .wait()
        .unwrap();
    first.leaves();
    let second = bench.stage.enter();
    assert_eq!(
        second.environment,
        [pair("PLACE", "over there"), pair("TOKEN", NEXT_KEY)]
    );
    bench.sees_state(session, &SessionState::Idle(None));

    // Removing the secret keeps the next start from running with it.
    bench
        .engine
        .delete_variable(agent_id(SCRIPTED), "TOKEN".into())
        .wait()
        .unwrap();
    second.leaves();
    bench.sees_state(
        session,
        &SessionState::CannotStart(Obstacle::NoSecret("TOKEN".into())),
    );

    assert!(bench.has_written("over there"));
    assert!(!bench.has_written("QZQZ"));
    assert!(!bench.has_written("RWRW"));
    assert!(!reveals_any(&format!("{:?}", bench.now())));
}

#[test]
fn a_provider_key_is_entered_replaced_and_removed_and_revives_a_paused_helper_at_once() {
    let bench = Bench::new();
    let mock = MockApi::start();
    mock.offer([mock_api::Model::new("m-1")]);
    let mut home = Provider::new(
        new_id(),
        "Home",
        Protocol::OpenAiChat,
        format!("{}/v1", mock.url()),
    );
    home.key = KeySource::Keyring;
    home.proxy = Proxy::None;
    home.retries = 0;
    home.models = vec![Model::new("m-1")];

    let mut settings = Settings::default();
    settings.helpers.set(
        Helper::Title,
        Runner::Model {
            provider: home.id,
            model: "m-1".into(),
            options: BTreeMap::new(),
        },
    );
    settings.providers.push(home.clone());
    bench.does(Command::Set {
        name: Settings::NAME.into(),
        value: serde_json::to_value(&settings).unwrap(),
    });

    assert_eq!(
        bench.engine.check_key(home.clone()).wait().unwrap(),
        Err(CallError::MissingKey)
    );
    // Without the key, the helper fails and pauses itself.
    let failed = bench
        .engine
        .draft(Helper::Title, "Fix the login".into())
        .wait()
        .unwrap();
    assert!(failed.fallback.is_some());

    // Entering the key makes both provider calls and the paused helper work at once.
    bench
        .engine
        .store_key(home.clone(), Secret::new(KEY))
        .wait()
        .unwrap()
        .unwrap();
    assert_eq!(bench.engine.check_key(home.clone()).wait().unwrap(), Ok(()));
    let listed = bench
        .engine
        .list_models(home.clone(), Cancel::new())
        .wait()
        .unwrap()
        .unwrap();
    assert_eq!(listed, [Model::new("m-1")]);
    mock.plain.push(Answer::new().text("ok"));
    bench
        .engine
        .test_model(
            home.clone(),
            Model::new("m-1"),
            BTreeMap::new(),
            Cancel::new(),
        )
        .wait()
        .unwrap()
        .unwrap();
    mock.plain.push(Answer::new().text("Mend the login"));
    let written = bench
        .engine
        .draft(Helper::Title, "Fix the login".into())
        .wait()
        .unwrap();
    assert_eq!((&*written.text, written.fallback), ("Mend the login", None));

    // Replacing a refused key under the same provider revives the helper at once without changing
    // settings.
    mock.plain.push(Failure::new(401, "Wrong key"));
    let refused = bench
        .engine
        .draft(Helper::Title, "Fix the login".into())
        .wait()
        .unwrap();
    assert!(refused.fallback.is_some());
    bench
        .engine
        .store_key(home.clone(), Secret::new(NEXT_KEY))
        .wait()
        .unwrap()
        .unwrap();
    mock.plain.push(Answer::new().text("Fresh title"));
    let revived = bench
        .engine
        .draft(Helper::Title, "Fix the login".into())
        .wait()
        .unwrap();
    assert_eq!((&*revived.text, revived.fallback), ("Fresh title", None));
    let last = mock.plain.requests().pop().unwrap();
    assert_eq!(
        last.http.headers["authorization"],
        format!("Bearer {NEXT_KEY}")
    );

    bench
        .engine
        .delete_key(home.clone())
        .wait()
        .unwrap()
        .unwrap();
    assert_eq!(
        bench.engine.check_key(home).wait().unwrap(),
        Err(CallError::MissingKey)
    );
    assert!(!bench.has_written("QZQZ"));
    assert!(!bench.has_written("RWRW"));
}

#[test]
fn a_locked_or_missing_keyring_refuses_every_secret_and_reveals_none() {
    let bench = Bench::new();
    let agent = AgentId(SCRIPTED.into());
    let variables = json!({"TOKEN": "Secret"});
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"agents": {SCRIPTED: {"environment": variables}}}),
    });
    let mut home = Provider::new(
        new_id(),
        "Home",
        Protocol::OpenAiChat,
        "https://api.example.com/v1",
    );
    home.key = KeySource::Keyring;

    for make_unavailable in [
        |keyring: &mia_engine::MemoryKeyring| keyring.lock(),
        |keyring: &mia_engine::MemoryKeyring| keyring.remove(),
    ] {
        make_unavailable(&bench.keyring);

        let var_err = bench
            .engine
            .store_variable(agent.clone(), "TOKEN".into(), Secret::new(KEY))
            .wait()
            .unwrap_err();
        assert!(matches!(var_err, Refused::Keyring(_)), "{var_err:?}");
        assert!(!reveals_any(&format!("{var_err} {var_err:?}")));

        let del_var_err = bench
            .engine
            .delete_variable(agent.clone(), "TOKEN".into())
            .wait()
            .unwrap_err();
        assert!(matches!(del_var_err, Refused::Keyring(_)));

        let key_err = bench
            .engine
            .store_key(home.clone(), Secret::new(KEY))
            .wait()
            .unwrap()
            .unwrap_err();
        assert!(matches!(key_err, CallError::Keyring(_)), "{key_err:?}");
        assert!(!reveals_any(&format!("{key_err} {key_err:?}")));

        let check_err = bench
            .engine
            .check_key(home.clone())
            .wait()
            .unwrap()
            .unwrap_err();
        assert!(matches!(check_err, CallError::Keyring(_)));

        let del_key_err = bench
            .engine
            .delete_key(home.clone())
            .wait()
            .unwrap()
            .unwrap_err();
        assert!(matches!(del_key_err, CallError::Keyring(_)));

        let found_err = bench.engine.find(agent.clone()).wait().unwrap_err();
        assert!(
            matches!(found_err, Refused::Agent(Obstacle::NoKeyring(_))),
            "{found_err:?}"
        );
    }
    assert!(!bench.has_written("QZQZ"));
}
