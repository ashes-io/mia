//! Scripts, what agents answer, and what comes of it. No agent is there.

use mia_workflow::{
    Answer, Answers, Input, Limits, Next, Progress, ScriptCall, ScriptError, ScriptFault,
    ScriptJob, ScriptPosition, check, run,
};
use serde_json::{Value, json};

type Result<T = ()> = std::result::Result<T, ScriptError>;

/// Which of the calls that wait are answered next.
type Order = fn(&[ScriptCall]) -> Vec<ScriptCall>;

const REVIEW: &str = r#"
def review(file):
    found = agent(f"Review {file}.", duty="review", schema={"type": "array"})
    for problem in found:
        agent("Fix this: " + problem, duty="build", name=file)
    return "%s: %d" % (file, len(found))

phase("Find")
files = agent("List the files.", duty="explore", schema={"type": "array"})
log("There are", len(files), "files.")
phase("Review")
for line in parallel(files, review):
    print(line)
agent("Sum it up.", duty="explore")
"#;

/// What the agents of these tests say.
fn agents(job: &ScriptJob) -> std::result::Result<Value, String> {
    Ok(match job.prompt.as_str() {
        "List the files." => json!(["a", "b", "c"]),
        "Review a." => json!(["one", "two"]),
        "Review b." => json!([]),
        "Review c." => json!(["three"]),
        "Fail." => return Err("no tokens left".to_owned()),
        prompt => json!(format!("<{prompt}>")),
    })
}

fn go(script: &str, answers: &Answers) -> Result<Progress> {
    run(&Input {
        script: script.to_owned(),
        answers: answers.clone(),
        ..Input::default()
    })
}

/// Plays a script to its end. Gives how it ended, and all that was asked by the way.
fn play(script: &str, order: Order) -> Result<(Progress, Vec<(String, ScriptJob)>)> {
    let mut answers = Answers::new();
    let mut asked = Vec::new();
    loop {
        let progress = go(script, &answers)?;
        let Next::Wait(calls) = &progress.next else {
            asked.sort_by(|(one, _): &(String, ScriptJob), (other, _)| one.cmp(other));
            return Ok((progress, asked));
        };
        assert!(calls.iter().all(|call| !answers.contains_key(&call.place)));
        for call in order(calls) {
            let result = agents(&call.job);
            asked.push((call.place.clone(), call.job.clone()));
            answers.insert(
                call.place,
                Answer {
                    job: call.job,
                    result,
                },
            );
        }
    }
}

fn all(calls: &[ScriptCall]) -> Vec<ScriptCall> {
    calls.to_vec()
}

fn waits_for(progress: &Progress) -> Vec<(String, &str)> {
    match &progress.next {
        Next::Wait(calls) => calls
            .iter()
            .map(|call| (call.place.clone(), call.job.prompt.as_str()))
            .collect(),
        Next::End(_) => Vec::new(),
    }
}

fn output(script: &str) -> Result<String> {
    match play(script, all)?.0.next {
        Next::End(output) => Ok(output),
        Next::Wait(_) => unreachable!("it was played to its end"),
    }
}

fn fault(script: &str) -> (Option<(usize, usize)>, ScriptFault) {
    let error = play(script, all).expect_err(script);
    let position = error
        .position
        .map(|ScriptPosition { line, column }| (line, column));
    (position, error.fault)
}

#[test]
fn a_script_comes_to_the_same_end_whichever_result_is_there_first() -> Result {
    let orders: [Order; 3] = [
        all,
        |calls| calls[..1].to_vec(),
        |calls| calls[calls.len() - 1..].to_vec(),
    ];
    let [at_once, first, last] = orders.map(|order| play(REVIEW, order));
    let at_once = at_once?;
    assert_eq!(at_once.0.next, Next::End("a: 2\nb: 0\nc: 1\n".to_owned()));
    let places: Vec<_> = at_once.1.iter().map(|(place, _)| place.as_str()).collect();
    assert_eq!(
        places,
        [
            "1", "2.1.1", "2.1.2", "2.1.3", "2.2.1", "2.3.1", "2.3.2", "3"
        ]
    );
    assert_eq!(first?, at_once);
    assert_eq!(last?, at_once);
    Ok(())
}

#[test]
fn all_items_of_parallel_wait_at_once_and_those_of_pipeline_one_by_one() -> Result {
    let script =
        |each: &str| format!("print({each}(['x', 'y'], lambda item: agent(item, duty='build')))");
    let progress = go(&script("parallel"), &Answers::new())?;
    assert_eq!(
        waits_for(&progress),
        [("1.1.1".to_owned(), "x"), ("1.2.1".to_owned(), "y")]
    );
    let progress = go(&script("pipeline"), &Answers::new())?;
    assert_eq!(waits_for(&progress), [("1.1.1".to_owned(), "x")]);
    for each in ["parallel", "pipeline"] {
        assert_eq!(output(&script(each))?, "[\"<x>\", \"<y>\"]\n");
    }
    Ok(())
}

#[test]
fn a_call_says_what_is_to_be_done_by_whom_and_where_the_script_says_so() -> Result {
    let script = "phase('Look')\nx = agent(\n    'Look.', duty='review', schema={'type': 'object', 'minimum': 0.5},\n    name='Eva', entry='hard parts')\n";
    let progress = go(script, &Answers::new())?;
    let Next::Wait(calls) = progress.next else {
        panic!("nobody was asked");
    };
    let [call] = calls.as_slice() else {
        panic!("{} calls", calls.len());
    };
    let schema = json!({"type": "object", "minimum": 0.5});
    let job = ScriptJob {
        prompt: "Look.".to_owned(),
        duty: "review".to_owned(),
        schema: schema.as_object().cloned().expect("it is one"),
        name: Some("Eva".to_owned()),
        entry: Some("hard parts".to_owned()),
    };
    assert_eq!(call.job, job);
    assert_eq!(call.phase.as_deref(), Some("Look"));
    assert_eq!(call.position, Some(ScriptPosition { line: 2, column: 5 }));

    let progress = go("agent('Look.', duty='review')", &Answers::new())?;
    let Next::Wait(calls) = progress.next else {
        panic!("nobody was asked");
    };
    assert_eq!(
        Value::from(calls[0].job.schema.clone()),
        json!({"type": "string"})
    );
    assert_eq!((&calls[0].job.name, &calls[0].phase), (&None, &None));
    Ok(())
}

#[test]
fn a_phase_that_begins_inside_of_an_item_ends_with_it() -> Result {
    let script = r#"
def one(item):
    log(item, "begins")
    phase("Late")
    log(item, "ends")
phase("Early")
parallel([1, 2], one)
log("after")
phase("Late")
"#;
    let progress = go(script, &Answers::new())?;
    let log: Vec<_> = progress
        .log
        .iter()
        .map(|line| {
            (
                line.phase.as_deref().unwrap_or_default(),
                line.text.as_str(),
            )
        })
        .collect();
    let expected = [
        ("Early", "1 begins"),
        ("Late", "1 ends"),
        ("Early", "2 begins"),
        ("Late", "2 ends"),
        ("Early", "after"),
    ];
    assert_eq!(log, expected);
    assert_eq!(progress.phases, ["Early", "Late"]);
    Ok(())
}

#[test]
fn a_script_gets_what_it_was_started_with() -> Result {
    let args = json!({"files": ["a", "b"], "most": 0.7, "count": 3, "none": null});
    let script = "print(args['files'][1], args['most'], args['count'] + 1, args['none'])";
    let progress = run(&Input {
        script: script.to_owned(),
        args: args.as_object().cloned().expect("it is one"),
        ..Input::default()
    })?;
    assert_eq!(progress.next, Next::End("b 0.7 4 None\n".to_owned()));
    assert_eq!(output("print(args)")?, "{}\n");
    Ok(())
}

#[test]
fn a_script_that_expects_a_failure_goes_on_without_the_result() -> Result {
    let script = r#"
def ask(prompt):
    return agent(prompt, duty="build", on_failure=None)
print(parallel(["Fail.", "Work."], ask))
"#;
    assert_eq!(output(script)?, "[None, \"<Work.>\"]\n");
    let script = script.replace(", on_failure=None", "");
    let (position, failed) = fault(&script);
    assert_eq!(position, Some((3, 12)));
    let ScriptFault::AgentFailed { place, why } = failed else {
        panic!("{failed}");
    };
    assert_eq!((&*place, &*why), ("1.1.1", "no tokens left"));
    Ok(())
}

#[test]
fn a_script_that_asks_for_something_else_at_the_same_place_is_stopped() -> Result {
    let script = r#"
done = []
def one(item):
    done.append(agent("Do %s." % item, duty="build"))
    agent("There are %d." % len(done), duty="review")
parallel(["a", "b"], one)
"#;
    // The second item is through first, and so the only one that is done.
    let error = play(script, |calls| calls[calls.len() - 1..].to_vec());
    let error = error.expect_err("its second call depends on who is first");
    assert_eq!(error.fault, ScriptFault::Changed);
    assert_eq!(error.position, Some(ScriptPosition { line: 5, column: 5 }));
    Ok(())
}

#[test]
fn a_name_stands_for_one_agent() -> Result {
    let script = r#"
agent("Look.", duty="review", name="Eva")
agent("Look again.", duty="review", name="Eva")
print("fine")
"#;
    assert_eq!(output(script)?, "fine\n");
    let two = ScriptFault::TwoWithOneName("Eva".to_owned());
    let other = script.replace("again.\", duty=\"review\"", "again.\", duty=\"build\"");
    assert_eq!(fault(&other), (Some((3, 1)), two.clone()));
    let other = script.replace("again.\", ", "again.\", entry=\"hard parts\", ");
    assert_eq!(fault(&other), (Some((3, 1)), two));
    Ok(())
}

#[test]
fn a_script_that_is_wrong_says_where() {
    let wrong = [
        ("x = 1\ndef f(:\n    pass\n", (2, 7), "unexpected symbol"),
        ("print('a' 'b')\n", (1, 11), "join them with `+`"),
        ("x = 1\ny = x.nothing\n", (2, 5), "no attribute"),
        (
            "def f():\n    return 1 // 0\n\nparallel([1], lambda _: f())\n",
            (2, 12),
            "ivision",
        ),
        ("agent('Look.')\n", (1, 1), "duty"),
        (
            "agent('Look.', duty='review', model='best')\n",
            (1, 1),
            "model",
        ),
        (
            "agent('Look.', duty='review', schema='text')\n",
            (1, 1),
            "schema",
        ),
        (
            "agent('Look.', duty='review', schema={'type': len})\n",
            (1, 1),
            "function",
        ),
        (
            "agent('Look.', duty='review', schema={'type': 'lines'})\n",
            (1, 1),
            "the schema/type: \"lines\"",
        ),
        ("while True:\n    pass\n", (1, 1), "while"),
        ("fail('no files')\n", (1, 1), "no files"),
        ("open('secrets')\n", (1, 1), "open"),
        ("load('other', 'x')\n", (1, 1), "load"),
        ("import os\n", (1, 1), "import"),
        ("def f(n):\n    return f(n + 1)\nf(0)\n", (2, 12), "stack"),
    ];
    for (script, place, words) in wrong {
        let (position, fault) = fault(script);
        assert_eq!(position, Some(place), "{script}\n{fault}");
        assert!(
            matches!(&fault, ScriptFault::Wrong(says) if says.contains(words)),
            "{script}\n{fault}"
        );
    }
}

/// An item that waits hides none that is wrong.
#[test]
fn a_script_with_a_mistake_starts_nobody() {
    let script = r#"
def one(item):
    if item == 2:
        fail("no")
    return agent("Work.", duty="build")
parallel([1, 2], one)
"#;
    let error = go(script, &Answers::new()).expect_err("the second item is wrong");
    assert_eq!(error.position, Some(ScriptPosition { line: 4, column: 9 }));
}

#[test]
fn what_never_ends_or_asks_for_too_much_is_stopped() {
    let stopped = |script: &str| {
        let input = Input {
            script: script.to_owned(),
            limits: Limits {
                steps: 100_000,
                agents: 10,
                ..Limits::default()
            },
            ..Input::default()
        };
        run(&input).map_err(|error| error.fault)
    };
    let ten = "parallel(range(10), lambda n: agent(str(n), duty='build'))";
    assert!(stopped(ten).is_ok());
    let more = ten.replace("10", "10000");
    assert_eq!(stopped(&more), Err(ScriptFault::TooManyAgents(10)));

    for endless in [
        "for a in range(1000000000):\n    pass\n",
        "x = [a for a in range(1000000000)]\n",
        "def f(n):\n    if n > 0:\n        f(n - 1)\n        f(n - 1)\nf(40)\n",
        "parallel(range(1000000), lambda n: n)\n",
    ] {
        assert_eq!(
            stopped(endless),
            Err(ScriptFault::TooManySteps(100_000)),
            "{endless}"
        );
    }
}

#[test]
fn an_agent_is_told_what_is_wrong_with_the_form_of_its_result() {
    let schema = json!({
        "type": "object",
        "properties": {
            "files": {"type": "array", "items": {"type": "string"}},
            "sure": {"type": "boolean"},
            "note": {"type": ["string", "null"]},
        },
        "required": ["files"],
    });
    let says = |result| check(schema.as_object().unwrap(), result);
    assert_eq!(
        says(json!({"files": ["a"], "sure": true})),
        Ok(json!({"files": ["a"], "sure": true}))
    );
    // Optional non-nullable nulls are stripped and stringified JSON is coerced in-process, while
    // nullable optional nulls remain intact.
    assert_eq!(
        says(json!(
            "{\"files\": [\"a\"], \"sure\": null, \"note\": null}"
        )),
        Ok(json!({"files": ["a"], "note": null}))
    );
    let wrong = [
        (json!("a"), "the result: value is not of type \"object\""),
        (
            json!({"files": ["a", 2], "sure": "yes"}),
            "the result/files/1: value is not of type \"string\"\n\
             the result/sure: value is not of type \"boolean\"",
        ),
        (json!({}), "the result: \"files\" is a required property"),
    ];
    for (result, words) in wrong {
        assert_eq!(says(result), Err(words.to_owned()));
    }

    // Legitimate recursive schemas still validate cleanly in-process.
    let tree = json!({
        "$defs": {
            "node": {
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "children": {"type": "array", "items": {"$ref": "#/$defs/node"}},
                },
                "required": ["name"],
            }
        },
        "$ref": "#/$defs/node",
    });
    assert_eq!(
        check(
            tree.as_object().unwrap(),
            json!({"name": "root", "children": [{"name": "leaf", "children": null}]})
        ),
        Ok(json!({"name": "root", "children": [{"name": "leaf"}]}))
    );
}

/// Starlark would like all numbers to keep all their digits, in every crate of mia. Then a fraction is no
/// number any more to types that find out from the JSON what they are.
#[test]
fn starlark_changes_nothing_about_how_mia_reads_json() {
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(untagged)]
    enum Either {
        Number(f64),
        Text(String),
    }
    let read = serde_json::from_str::<Either>("0.7");
    assert_eq!(read.expect("it is a number"), Either::Number(0.7));
}
