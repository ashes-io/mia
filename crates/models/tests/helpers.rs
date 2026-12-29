//! Small text jobs run through an agent, and their rule fallback when the agent fails.

use std::cell::RefCell;

use jiff::Timestamp;
use mia_models::{Cancel, Draft, Fallback, Helper, HelperError, Helpers, Job};

const HELPERS: [Helper; 4] = Helper::ALL;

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

fn no_agent(_: &str, _: &Cancel) -> Result<String, String> {
    Err("no agent is installed".into())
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
fn an_agent_gets_the_job_in_one_prompt() {
    let mut prompts = Vec::new();
    for helper in HELPERS {
        let started = RefCell::new(Vec::new());
        let agent = |prompt: &str, _: &Cancel| {
            started.borrow_mut().push(prompt.to_owned());
            Ok("\nMend the login\n\nIt looped.\n".into())
        };
        let draft = Helpers::default().run(&job(helper), &agent, &Cancel::new(), at(0));

        // A title has one line. All others are taken as they are.
        let expected = match helper {
            Helper::Title => "Mend the login",
            _ => "Mend the login\n\nIt looped.",
        };
        assert_eq!(draft, plain(expected), "{helper:?}");
        let [prompt] = &started.into_inner()[..] else {
            panic!("the agent ran once");
        };
        assert!(
            prompt.contains("简体中文") && !prompt.contains("{language}"),
            "{prompt}"
        );
        assert!(
            prompt.contains("<material>") && prompt.contains(MATERIAL),
            "{prompt}"
        );
        prompts.push(prompt.clone());
    }
    prompts.dedup();
    assert_eq!(prompts.len(), HELPERS.len());
}

#[test]
fn when_the_agent_fails_every_helper_falls_back_to_its_rule() {
    for helper in HELPERS {
        let draft = Helpers::default().run(&job(helper), &no_agent, &Cancel::new(), at(0));
        assert_eq!(draft.text, rule(helper));
        assert_eq!(
            draft.fallback,
            Some(Fallback {
                error: HelperError::Agent("no agent is installed".into()),
                paused_until: Some(at(30)),
            }),
            "{helper:?}"
        );
    }
}

#[test]
fn a_failed_helper_pauses_longer_each_time_and_says_why() {
    let helpers = Helpers::default();
    let calls = RefCell::new(0usize);
    let reply = RefCell::new(Err::<String, String>("Broken".into()));
    let agent = |_: &str, _: &Cancel| {
        *calls.borrow_mut() += 1;
        reply.borrow().clone()
    };
    let run = |now| helpers.run(&job(Helper::Title), &agent, &Cancel::new(), at(now));
    let broken = |until| Draft {
        text: "Fix the login page".into(),
        fallback: Some(Fallback {
            error: HelperError::Agent("Broken".into()),
            paused_until: Some(at(until)),
        }),
    };

    assert_eq!(run(0), broken(30));
    assert_eq!(run(29), broken(30));
    assert_eq!(*calls.borrow(), 1);

    assert_eq!(run(30), broken(30 + 120));
    assert_eq!(run(150), broken(150 + 1800));
    assert_eq!(run(1950), broken(1950 + 1800));
    assert_eq!(*calls.borrow(), 4);

    // The others are not affected.
    *reply.borrow_mut() = Ok("Mend the login".into());
    let draft = helpers.run(
        &job(Helper::CommitMessage),
        &agent,
        &Cancel::new(),
        at(1951),
    );
    assert_eq!(draft, plain("Mend the login"));

    // A success ends the count.
    assert_eq!(run(3750), plain("Mend the login"));
    *reply.borrow_mut() = Err("Broken".into());
    assert_eq!(run(3751), broken(3751 + 30));
}

#[test]
fn a_paused_helper_works_again_when_resumed() {
    let helpers = Helpers::default();
    assert!(
        helpers
            .run(&job(Helper::Title), &no_agent, &Cancel::new(), at(0))
            .fallback
            .is_some()
    );
    helpers.resume(Helper::Title);
    let ok = |_: &str, _: &Cancel| Ok("Mend the login".into());
    assert_eq!(
        helpers.run(&job(Helper::Title), &ok, &Cancel::new(), at(1)),
        plain("Mend the login")
    );
}

#[test]
fn an_empty_reply_counts_as_a_failure() {
    let silent = |_: &str, _: &Cancel| Ok(" \n".into());
    let draft = Helpers::default().run(&job(Helper::Title), &silent, &Cancel::new(), at(0));
    assert_eq!(draft.text, "Fix the login page");
    assert_eq!(draft.fallback.unwrap().error, HelperError::Empty);
}

#[test]
fn a_cancelled_job_is_no_failure() {
    let helpers = Helpers::default();
    let cancel = Cancel::new();
    cancel.cancel();
    let cancelled = |_: &str, _: &Cancel| Err("nobody wants it any more".into());
    let draft = helpers.run(&job(Helper::Title), &cancelled, &cancel, at(0));
    assert_eq!(
        draft.fallback,
        Some(Fallback {
            error: HelperError::Agent("nobody wants it any more".into()),
            paused_until: None,
        })
    );

    let ok = |_: &str, _: &Cancel| Ok("Mend the login".into());
    let next = helpers.run(&job(Helper::Title), &ok, &Cancel::new(), at(1));
    assert_eq!(next, plain("Mend the login"));
}

#[test]
fn without_material_there_is_nothing_to_ask() {
    let nobody = |_: &str, _: &Cancel| panic!("an agent was started");
    for helper in HELPERS {
        let empty = Job {
            material: " \n",
            ..job(helper)
        };
        let draft = Helpers::default().run(&empty, &nobody, &Cancel::new(), at(0));
        assert_eq!(draft, plain(""));
    }
}

#[test]
fn material_is_cut_on_a_character_boundary() {
    let material = "改".repeat(100_000);
    let long = Job {
        material: &material,
        ..job(Helper::CommitMessage)
    };
    let seen = RefCell::new(0usize);
    let agent = |prompt: &str, _: &Cancel| {
        *seen.borrow_mut() = prompt.matches('改').count();
        Ok("Trimmed".into())
    };
    let draft = Helpers::default().run(&long, &agent, &Cancel::new(), at(0));
    assert_eq!(draft, plain("Trimmed"));
    assert_eq!(*seen.borrow(), 33_333);
}
