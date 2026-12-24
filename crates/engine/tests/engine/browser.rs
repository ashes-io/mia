//! The browser that the engine holds for the sessions.

use std::fs;

use mia_browser::{NoBrowser, Program, Source};
use mia_domain::{BrowserSettings, Command, Refused};
use serde_json::json;

use crate::bench::Bench;

#[test]
fn it_is_the_one_that_the_user_has_chosen() {
    let bench = Bench::new();
    let program = bench.folder.path().join("my-browser");
    let set = |bench: &Bench, program: Option<_>| {
        let settings = BrowserSettings {
            program,
            mirror: None,
        };
        bench.does(Command::Set {
            name: BrowserSettings::NAME.into(),
            value: json!(settings),
        });
    };
    let found = |bench: &Bench| bench.engine.browser().programs().find();

    set(&bench, Some(program.clone()));
    let missing = NoBrowser::ChosenMissing(program.clone());
    assert_eq!(found(&bench), Err(missing));

    fs::write(&program, "").unwrap();
    let bench = bench.restart();
    let chosen = Program {
        path: program,
        source: Source::Chosen,
    };
    assert_eq!(found(&bench), Ok(chosen));

    set(&bench, None);
    let other = found(&bench).expect("there is one in the test image");
    assert_eq!(other.source, Source::Installed);
}

#[test]
fn settings_that_make_no_sense_are_refused() {
    let bench = Bench::new();
    let wrong = bench.tries(Command::Set {
        name: BrowserSettings::NAME.into(),
        value: json!({"program": 7}),
    });
    assert!(matches!(wrong, Err(Refused::WrongSetting(_))), "{wrong:?}");
}
