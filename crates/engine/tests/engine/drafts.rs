//! Short texts that an agent writes in the background.

use mia_agents::OpenError;
use mia_domain::*;
use mia_engine::Answer;
use mia_models::{Draft, Helper, HelperError};
use serde_json::json;

use crate::{agent::*, bench::*};

#[test]
fn an_agent_writes_a_text_and_is_gone_afterwards() {
    let bench = Bench::new();
    let draft = bench.commit_message();
    let agent = bench.stage.enter();
    let prompt = agent.begins();
    assert!(prompt.contains("+fn parse() {}"), "{prompt}");
    agent.says("Let me see.");
    agent.says("Add a parser");
    let folder = agent.setup.private.clone();
    agent.ends(Outcome::Completed);
    agent.leaves();
    let draft = draft.wait().unwrap();
    assert_eq!((&*draft.text, draft.fallback), ("Add a parser", None));
    assert!(!folder.exists());
    // It is no session of anybody's.
    assert!(bench.sees(|_| true).sessions.is_empty());
}

#[test]
fn the_default_agent_writes_with_what_is_usually_chosen_for_it() {
    let bench = Bench::new();
    let selection = json!({"model": "large", "options": {}});
    bench.does(Command::Set {
        name: AgentSettings::NAME.into(),
        value: json!({"default": OTHER, "agents": {OTHER: {"selection": selection}}}),
    });
    let draft = bench.commit_message();
    let agent = bench.stage.enter();
    assert_eq!(agent.agent, OTHER);
    let model = agent.setup.settings.selection.model.clone();
    assert_eq!(model.as_deref(), Some("large"));
    agent.begins();
    agent.ends(Outcome::Completed);
    agent.leaves();
    draft.wait().unwrap();
}

#[test]
fn an_agent_that_writes_nothing_is_named_as_the_reason() {
    let bench = Bench::new();
    let why = |draft: Answer<Draft>| draft.wait().unwrap().fallback.unwrap().error;
    bench
        .stage
        .fail_next(OpenError::Refused("Not signed in".into()));
    let refused = why(bench.commit_message());
    assert!(refused.to_string().contains("Not signed in"), "{refused}");
    assert!(matches!(refused, HelperError::Agent(_)));
}

#[test]
fn a_text_that_is_being_written_does_not_keep_mia_from_ending() {
    let bench = Bench::new();
    let draft = bench.commit_message();
    let agent = bench.stage.enter();
    agent.begins();
    std::thread::scope(|scope| {
        scope.spawn(|| assert!(bench.engine.quit(PATIENCE)));
        agent.leaves();
    });
    assert!(draft.wait().is_ok_and(|draft| draft.text.is_empty()));
}

impl Bench {
    fn commit_message(&self) -> Answer<Draft> {
        let diff = "diff --git a/parser.rs b/parser.rs\n+fn parse() {}".into();
        self.engine
            .draft(Helper::CommitMessage, diff, "English".into())
    }
}
