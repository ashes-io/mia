//! The small text jobs: who does them, and what happens when that fails.

mod common;

use std::{cell::RefCell, time::Duration};

use common::{chosen, id, option, provider, text};
use jiff::Timestamp;
use mia_domain::{AgentChoice, AgentId, OptionKind, Selection};
use mia_models::{
    CallError, Cancel, Draft, Fallback, Helper, HelperError, Helpers, Job, Model,
    ProcessEnvironment, Protocol, Runner, Settings, VALUE,
};
use mock_api::{Answer, Failure, Message, MockApi};
use serde_json::json;

const HELPERS: [Helper; 4] = [
    Helper::Title,
    Helper::CommitMessage,
    Helper::PullRequest,
    Helper::RunSummary,
];

const MATERIAL: &str = "\n  Fix the login page  \nIt loops.";

fn job(helper: Helper) -> Job<'static> {
    Job {
        helper,
        material: MATERIAL,
        language: "简体中文",
    }
}

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_second(1_800_000_000 + seconds).unwrap()
}

fn no_agent(_: Option<&AgentChoice>, _: &str, _: &Cancel) -> Result<String, String> {
    Err("no agent is installed".into())
}

/// Settings in which this server's model does every job.
fn with_model(mock: &MockApi) -> Settings {
    let mut provider = provider(mock, Protocol::OpenAiChat);
    let effort = option(
        "effort",
        OptionKind::Text,
        json!({"reasoning_effort": VALUE}),
    );
    provider.models.push(Model {
        options: vec![effort],
        ..Model::new("m-1")
    });
    let mut settings = Settings::default();
    for helper in HELPERS {
        let runner = Runner::Model {
            provider: provider.id,
            model: "m-1".into(),
            options: chosen(&[("effort", text("low"))]),
        };
        settings.helpers.set(helper, runner);
    }
    settings.providers.push(provider);
    settings
}

/// What the plain rule makes of [`MATERIAL`].
fn rule(helper: Helper) -> &'static str {
    match helper {
        Helper::Title | Helper::RunSummary => "Fix the login page",
        Helper::CommitMessage | Helper::PullRequest => "",
    }
}

fn plain(text: &str) -> Draft {
    Draft {
        text: text.into(),
        fallback: None,
    }
}

#[test]
fn with_nothing_configured_every_helper_still_gives_a_draft() {
    let helpers = Helpers::default();
    for helper in HELPERS {
        let draft = helpers.run(
            &job(helper),
            &Settings::default(),
            &ProcessEnvironment,
            &no_agent,
            &Cancel::new(),
            at(0),
        );
        assert_eq!(draft.text, rule(helper));
        // Nobody asked for these two, so nothing is tried and there is nothing to report.
        let quiet = matches!(helper, Helper::Title | Helper::RunSummary);
        let fallback = (!quiet).then(|| Fallback {
            error: HelperError::Agent("no agent is installed".into()),
            paused_until: Some(at(30)),
        });
        assert_eq!(draft.fallback, fallback, "{helper:?}");
    }
}

#[test]
fn the_rule_asks_nobody() {
    let mut settings = Settings::default();
    for helper in HELPERS {
        settings.helpers.set(helper, Runner::Rule);
        let nobody = |_: Option<&AgentChoice>, _: &str, _: &Cancel| panic!("an agent was started");
        let draft = Helpers::default().run(
            &job(helper),
            &settings,
            &ProcessEnvironment,
            &nobody,
            &Cancel::new(),
            at(0),
        );
        assert_eq!(draft, plain(rule(helper)));
    }
}

#[test]
fn an_agent_gets_the_job_in_one_prompt() {
    let claude = AgentChoice {
        agent: AgentId("claude".into()),
        selection: Selection {
            model: Some("haiku".into()),
            ..Selection::default()
        },
    };
    for choice in [None, Some(claude)] {
        for helper in HELPERS {
            let mut settings = Settings::default();
            settings.helpers.set(helper, Runner::Agent(choice.clone()));
            let started = RefCell::new(Vec::new());
            let agent = |choice: Option<&AgentChoice>, prompt: &str, _: &Cancel| {
                started
                    .borrow_mut()
                    .push((choice.cloned(), prompt.to_owned()));
                Ok("\nMend the login\n\nIt looped.\n".into())
            };
            let draft = Helpers::default().run(
                &job(helper),
                &settings,
                &ProcessEnvironment,
                &agent,
                &Cancel::new(),
                at(0),
            );

            // A title has one line. All others are taken as they are.
            let expected = match helper {
                Helper::Title => "Mend the login",
                _ => "Mend the login\n\nIt looped.",
            };
            assert_eq!(draft, plain(expected), "{helper:?}");
            let started = started.into_inner();
            assert_eq!(started.len(), 1);
            assert_eq!(started[0].0, choice);
            assert!(started[0].1.contains("简体中文"));
            assert!(started[0].1.contains(MATERIAL));
        }
    }
}

#[test]
fn a_model_gets_the_job_with_the_options_chosen_for_it() {
    let mock = MockApi::start();
    let settings = with_model(&mock);
    let mut instructions = Vec::new();
    for helper in HELPERS {
        mock.plain.push(Answer::new().text("Mend the login\n"));
        let draft = Helpers::default().run(
            &job(helper),
            &settings,
            &ProcessEnvironment,
            &no_agent,
            &Cancel::new(),
            at(0),
        );
        assert_eq!(draft, plain("Mend the login"));

        let request = mock.plain.requests().pop().unwrap();
        assert_eq!(request.options["reasoning_effort"], "low");
        let [Message::System(system), Message::User(user)] = &request.messages[..] else {
            panic!("{:?}", request.messages)
        };
        assert!(user.contains(MATERIAL));
        assert!(
            system.contains("简体中文") && !system.contains('{'),
            "{system}"
        );
        instructions.push(system.clone());
    }
    instructions.dedup();
    assert_eq!(instructions.len(), HELPERS.len());
}

#[test]
fn a_failed_helper_pauses_longer_each_time_and_says_why() {
    let mock = MockApi::start();
    let settings = with_model(&mock);
    let helpers = Helpers::default();
    let run = |now| {
        helpers.run(
            &job(Helper::Title),
            &settings,
            &ProcessEnvironment,
            &no_agent,
            &Cancel::new(),
            at(now),
        )
    };
    let broken = |until| Draft {
        text: "Fix the login page".into(),
        fallback: Some(Fallback {
            error: HelperError::Call(CallError::ServerFailed {
                status: 500,
                message: "Broken".into(),
            }),
            paused_until: Some(at(until)),
        }),
    };
    mock.plain.always(Failure::new(500, "Broken"));
    assert_eq!(run(0), broken(30));
    assert_eq!(run(29), broken(30));
    assert_eq!(mock.plain.requests().len(), 1);

    assert_eq!(run(30), broken(30 + 120));
    assert_eq!(run(150), broken(150 + 1800));
    assert_eq!(run(1950), broken(1950 + 1800));
    assert_eq!(mock.plain.requests().len(), 4);

    // The others are not affected.
    mock.plain.always(Answer::new().text("Mend the login"));
    let other = job(Helper::CommitMessage);
    let draft = helpers.run(
        &other,
        &settings,
        &ProcessEnvironment,
        &no_agent,
        &Cancel::new(),
        at(1951),
    );
    assert_eq!(draft, plain("Mend the login"));

    // A success ends the count.
    assert_eq!(run(3750), plain("Mend the login"));
    mock.plain.push(Failure::new(500, "Broken"));
    assert_eq!(run(3751), broken(3751 + 30));
}

#[test]
fn a_paused_helper_works_again_when_the_user_wants_it_to() {
    let mock = MockApi::start();
    let settings = with_model(&mock);
    let helpers = Helpers::default();
    let run = |now| {
        helpers.run(
            &job(Helper::Title),
            &settings,
            &ProcessEnvironment,
            &no_agent,
            &Cancel::new(),
            at(now),
        )
    };
    mock.plain.push(Failure::new(401, "No"));
    assert!(run(0).fallback.is_some());
    helpers.resume(Helper::Title);
    assert_eq!(run(1), plain("ok"));
}

#[test]
fn a_helper_pauses_for_as_long_as_the_provider_asks() {
    let mock = MockApi::start();
    let settings = with_model(&mock);
    mock.plain
        .push(Failure::new(429, "Come back later").header("retry-after", "3600"));
    let draft = Helpers::default().run(
        &job(Helper::Title),
        &settings,
        &ProcessEnvironment,
        &no_agent,
        &Cancel::new(),
        at(0),
    );
    assert_eq!(draft.fallback.unwrap().paused_until, Some(at(3600)));
}

#[test]
fn a_model_that_has_been_removed_is_reported() {
    let mock = MockApi::start();
    let mut settings = with_model(&mock);
    settings.providers[0].models.clear();
    let run = |settings: &Settings| {
        let job = job(Helper::Title);
        let draft = Helpers::default().run(
            &job,
            settings,
            &ProcessEnvironment,
            &no_agent,
            &Cancel::new(),
            at(0),
        );
        draft.fallback.unwrap().error
    };
    assert_eq!(run(&settings), HelperError::ModelRemoved);
    settings.providers[0].id = id(9);
    assert_eq!(run(&settings), HelperError::ModelRemoved);
}

#[test]
fn an_empty_reply_counts_as_a_failure() {
    let mut settings = Settings::default();
    settings.helpers.set(Helper::Title, Runner::Agent(None));
    let silent = |_: Option<&AgentChoice>, _: &str, _: &Cancel| Ok(" \n".into());
    let draft = Helpers::default().run(
        &job(Helper::Title),
        &settings,
        &ProcessEnvironment,
        &silent,
        &Cancel::new(),
        at(0),
    );
    assert_eq!(draft.text, "Fix the login page");
    assert_eq!(draft.fallback.unwrap().error, HelperError::Empty);
}

#[test]
fn a_cancelled_job_is_no_failure() {
    let helpers = Helpers::default();
    let mock = MockApi::start();
    let settings = with_model(&mock);
    let cancel = Cancel::new();
    cancel.cancel();
    let draft = helpers.run(
        &job(Helper::Title),
        &settings,
        &ProcessEnvironment,
        &no_agent,
        &cancel,
        at(0),
    );
    let expected = Fallback {
        error: HelperError::Call(CallError::Cancelled),
        paused_until: None,
    };
    assert_eq!(draft.fallback, Some(expected));
    let draft = helpers.run(
        &job(Helper::Title),
        &settings,
        &ProcessEnvironment,
        &no_agent,
        &Cancel::new(),
        at(1),
    );
    assert_eq!(draft, plain("ok"));
}

#[test]
fn without_material_there_is_nothing_to_ask() {
    let mock = MockApi::start();
    let settings = with_model(&mock);
    for helper in HELPERS {
        let empty = Job {
            material: " \n",
            ..job(helper)
        };
        let draft = Helpers::default().run(
            &empty,
            &settings,
            &ProcessEnvironment,
            &no_agent,
            &Cancel::new(),
            at(0),
        );
        assert_eq!(draft, plain(""));
    }
    assert!(mock.plain.requests().is_empty());
}

#[test]
fn material_is_cut_to_what_the_model_can_read() {
    let mock = MockApi::start();
    let mut settings = with_model(&mock);
    let material = "改".repeat(100_000);
    let long = Job {
        material: &material,
        ..job(Helper::CommitMessage)
    };
    let given = |settings: &Settings| {
        Helpers::default().run(
            &long,
            settings,
            &ProcessEnvironment,
            &no_agent,
            &Cancel::new(),
            at(0),
        );
        let request = mock.plain.requests().pop().unwrap();
        request.http.body["messages"][1]["content"]
            .as_str()
            .unwrap()
            .matches('改')
            .count()
    };
    assert_eq!(given(&settings), 33_333);
    settings.providers[0].models[0].context_window = Some(8_000);
    assert_eq!(given(&settings), 5_333);
}

#[test]
fn a_hanging_job_ends_when_it_is_cancelled() {
    let mock = MockApi::start();
    let settings = with_model(&mock);
    mock.plain.push(Answer::new().hold("never"));
    let cancel = Cancel::new();
    std::thread::scope(|threads| {
        threads.spawn(|| {
            mock.plain.wait_for(1);
            cancel.cancel();
        });
        let start = std::time::Instant::now();
        let draft = Helpers::default().run(
            &job(Helper::Title),
            &settings,
            &ProcessEnvironment,
            &no_agent,
            &cancel,
            at(0),
        );
        assert_eq!(draft.fallback.unwrap().paused_until, None);
        assert!(start.elapsed() < Duration::from_secs(20));
    });
}
