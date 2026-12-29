//! Secret environment variables of agents: kept in the keyring, effective at once, and written
//! nowhere else.

use mia_domain::*;
use mia_models::Helper;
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
fn entering_a_secret_variable_revives_a_paused_helper_at_once() {
    let bench = Bench::new();
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({
            "default": SCRIPTED,
            "agents": {SCRIPTED: {"environment": {"TOKEN": "Secret"}}}
        }),
    });

    // Without the secret, the helper fails and pauses itself.
    let failed = bench
        .engine
        .draft(
            Helper::CommitMessage,
            "diff --git a/a.rs b/a.rs\n+fn a() {}".into(),
        )
        .wait()
        .unwrap();
    assert!(failed.fallback.is_some());

    // Entering the secret revives the paused helper at once without waiting for the pause to end.
    bench
        .engine
        .store_variable(AgentId(SCRIPTED.into()), "TOKEN".into(), Secret::new(KEY))
        .wait()
        .unwrap();
    let pending = bench.engine.draft(
        Helper::CommitMessage,
        "diff --git a/a.rs b/a.rs\n+fn a() {}".into(),
    );
    let writer = bench.stage.enter();
    assert_eq!(writer.environment, [("TOKEN".to_owned(), KEY.to_owned())]);
    writer.begins();
    writer.says("Add helper function");
    writer.ends(Outcome::Completed);
    writer.leaves();
    let written = pending.wait().unwrap();
    assert_eq!(
        (&*written.text, written.fallback),
        ("Add helper function", None)
    );
    assert!(!bench.has_written("QZQZ"));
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

        let found_err = bench.engine.find(agent.clone()).wait().unwrap_err();
        assert!(
            matches!(found_err, Refused::Agent(Obstacle::NoKeyring(_))),
            "{found_err:?}"
        );
    }
    assert!(!bench.has_written("QZQZ"));
}
