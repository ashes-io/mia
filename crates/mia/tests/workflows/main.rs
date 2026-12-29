//! Scripts of workflows, run by a mia that does nothing else.

use std::path::Path;

use mia_workflow::{
    Answer, Input, Limits, Next, Progress, ScriptError, ScriptFault, ScriptPosition, check, run,
    run_apart,
};
use serde_json::{Value, json};

const MIA: &str = env!("CARGO_BIN_EXE_mia");

fn apart(script: &str) -> Result<Progress, ScriptError> {
    let input = Input {
        script: script.to_owned(),
        ..Input::default()
    };
    run_apart(Path::new(MIA), &input)
}

#[track_caller]
fn broken(result: Result<Progress, ScriptError>) -> String {
    match result {
        Err(ScriptError {
            position: None,
            fault: ScriptFault::Broken(reason),
        }) => reason,
        other => panic!("{other:?}"),
    }
}

/// Everything that goes over and comes back is the same as without the way, at every step.
#[test]
fn a_script_comes_as_far_apart_as_it_does_here() {
    let script = r#"
phase("Look")
log("There are", len(args["files"]), "files.")
def one(file):
    schema = {"type": "number", "enum": [n / 7 for n in range(3400, 3500)] + [args["most"]]}
    found = agent(file, duty="review", schema=schema, name=file, on_failure=None)
    return found and agent("Half of %s?" % (found / 7), duty="explore", entry="hard parts")
print(parallel(args["files"], one))
"#;
    let args = json!({"files": ["a", "b", "看"], "most": 1e300 / 7.0});
    let mut input = Input {
        script: script.to_owned(),
        args: args.as_object().cloned().unwrap(),
        ..Input::default()
    };
    let mut steps = 0;
    loop {
        let progress = run_apart(Path::new(MIA), &input).unwrap();
        assert_eq!(progress, run(&input).unwrap());
        let Next::Wait(calls) = progress.next else {
            assert_eq!(
                progress.next,
                Next::End("[\"yes\", None, \"yes\"]\n".to_owned())
            );
            break;
        };
        for call in calls {
            let result = match call.job.prompt.as_str() {
                "b" => Err("no tokens left".to_owned()),
                "a" | "看" => Ok(json!(0.3)),
                _ => Ok(json!("yes")),
            };
            let job = call.job;
            input.answers.insert(call.place, Answer { job, result });
        }
        steps += 1;
    }
    assert_eq!(steps, 2);
}

/// Pathologically deep schemas are refused in-process without overflowing the stack.
#[test]
fn what_is_wrong_with_a_result_comes_back() {
    let validate = |schema: Value| {
        let schema = schema.as_object().unwrap();
        check(schema, json!("aaaa"))
    };
    assert_eq!(validate(json!({"type": "string"})), Ok(json!("aaaa")));
    let words = "the result: value is not of type \"array\"";
    assert_eq!(validate(json!({"type": "array"})), Err(words.to_owned()));
    let defs: serde_json::Map<_, _> = (0..30_000)
        .map(|n| {
            (
                format!("d{n}"),
                json!({"allOf": [{"$ref": format!("#/$defs/d{}", n + 1)}]}),
            )
        })
        .chain([("d30000".to_owned(), json!({"type": "string"}))])
        .collect();
    let deep = json!({"$defs": defs, "$ref": "#/$defs/d0"});
    let reason = validate(deep).unwrap_err();
    assert!(reason.contains("the schema"), "{reason}");
}

#[test]
fn a_mistake_in_a_script_comes_back_with_its_place() {
    let Err(ScriptError { position, fault }) = apart("x = 1\ny = x.nothing\n") else {
        panic!("it has a mistake");
    };
    assert_eq!(position, Some(ScriptPosition { line: 2, column: 5 }));
    assert!(matches!(fault, ScriptFault::Wrong(_)), "{fault}");
}

/// The limits of the interpreter do not see any of these.
#[test]
fn a_script_that_uses_up_its_program_ends_only_that() {
    let nested = format!("x = {}{}", "(".repeat(30_000), ")".repeat(30_000));
    let deep = "x = []\nfor _ in range(500000):\n    x = [x]\nprint(x)\n";
    let long = "x = 'x'\nfor _ in range(60):\n    x = x + x\n";
    let large = "x = ['x' * 2000000000 for _ in range(10)]\n";
    let list = "x = list(range(2000000000))\n";
    for script in [&nested, deep, long, large, list] {
        let reason = broken(apart(script));
        assert!(!reason.contains("core dumped"), "{reason}");
    }
    assert!(apart("print('still here')").is_ok());
}

#[test]
fn a_script_that_takes_too_long_is_ended() {
    let input = Input {
        script: "x = [max(range(2000000000)) for _ in range(900)]\n".to_owned(),
        limits: Limits {
            seconds: 1,
            ..Limits::default()
        },
        ..Input::default()
    };
    let error = run_apart(Path::new(MIA), &input).unwrap_err();
    assert_eq!(error.fault, ScriptFault::TooLong(1));
}

#[test]
fn a_program_that_is_missing_or_answers_nonsense_is_a_fault_of_the_workflow() {
    for program in ["/no/such/mia", "/bin/echo", "/bin/false", "/usr/bin/yes"] {
        broken(run_apart(Path::new(program), &Input::default()));
    }
}

/// More than fits into a pipe, for a program that reads nothing.
#[test]
fn a_program_that_does_not_listen_holds_nobody_up() {
    let input = Input {
        script: "#".repeat(10_000_000),
        ..Input::default()
    };
    broken(run_apart(Path::new("/bin/true"), &input));
}

#[test]
fn the_program_gets_nothing_of_the_environment() {
    let bare = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/workflows/bare.sh"
    ));
    assert!(run_apart(bare, &Input::default()).is_ok());
}
