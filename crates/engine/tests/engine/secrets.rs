//! Variables of an agent whose values are nobody else's business.

use mia_domain::*;
use mia_keyring::Secret;
use serde_json::json;

use crate::{agent::*, bench::*, desktop::Desktop};

#[test]
fn a_secret_variable_reaches_the_agent_but_none_of_the_files_of_mia() {
    Desktop::start().run("secrets::start_with_a_secret_variable");
}

#[test]
#[ignore = "started by another test"]
fn start_with_a_secret_variable() {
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

    let of = |agent: &str| Secret::variable(&AgentId(agent.into()), "TOKEN");
    of(OTHER).store("somebody else's").unwrap();
    of(SCRIPTED).store("QZQZ").unwrap();
    bench.does(SessionCommand::Resume(session));
    let agent = bench.stage.enter();
    let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    assert_eq!(
        agent.environment,
        [pair("PLACE", "over there"), pair("TOKEN", "QZQZ")]
    );
    assert!(bench.has_written("over there"));
    assert!(!bench.has_written("QZQZ"));
}
