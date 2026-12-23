//! The program, driven through its standard input and output as a shell script would.

mod common;

use std::{
    io::{BufRead as _, BufReader, Lines, Write as _},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

use common::{ANTHROPIC, anthropic_request, curl_at, response};
use serde_json::{Value, json};

struct Program {
    child: Child,
    /// Taking it away ends the program's input.
    input: Option<ChildStdin>,
    output: Lines<BufReader<ChildStdout>>,
}

impl Program {
    fn start(arguments: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mock-api"))
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap()).lines();
        Self {
            input: child.stdin.take(),
            output,
            child,
        }
    }

    fn say(&mut self, line: Value) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn hear(&mut self) -> Value {
        serde_json::from_str(&self.output.next().expect("another line").unwrap()).unwrap()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn replies_go_in_and_requests_come_out_as_json_lines() {
    let mut program = Program::start(&[]);
    let url = program.hear()["url"].as_str().unwrap().to_owned();
    program.say(json!({"agent": {
        "steps": [{"think": "Hm."}, {"text": "Hel"}, {"pause_ms": 1}, {"text": "lo"}, {"hold": "gate"},
                  "malformed", {"call": {"name": "Write", "arguments": {"path": "a"}}}],
        "usage": {"output": 7, "reasoning": 0},
    }}));
    program.say(json!({"agent_always": {"status": 429, "message": "Slow down", "headers": {"retry-after": "1"}}}));
    program.say(json!({"plain": {"steps": [{"text": "cut"}], "cut": true}}));
    program.say(json!({"plain_always": {"steps": []}}));
    program.say(json!({"release": "gate"}));
    let ask = |request: &Value| response(curl_at(&url, ANTHROPIC, request).output().unwrap());

    let request = anthropic_request();
    let mut title = request.clone();
    title["tools"] = json!([]);
    // Lines are read in order, so once the cut answer comes, every reply is in place.
    while ask(&title).complete {
        program.hear();
    }
    assert_eq!(program.hear()["plain"]["model"], "claude-opus-5-6");
    let answer = ask(&request);
    assert!(answer.complete);
    assert!(answer.data.contains(&json!("{\"oops")));
    let end = answer
        .data
        .iter()
        .find(|event| event["type"] == "message_delta")
        .unwrap();
    assert_eq!(
        (&end["delta"]["stop_reason"], &end["usage"]["output_tokens"]),
        (&json!("tool_use"), &json!(7))
    );
    assert_eq!(ask(&request).status, 429);

    let heard = program.hear();
    assert_eq!(
        heard["agent"]["messages"],
        json!([{"user": "Say something."}])
    );
    assert_eq!(heard["agent"]["tools"], json!(["Write"]));
    assert_eq!(heard["agent"]["options"], json!({"max_tokens": 128000}));
    assert_eq!(heard["agent"]["http"]["path"], ANTHROPIC);
}

#[test]
fn it_listens_on_the_port_it_is_given_and_goes_on_when_its_input_ends() {
    // Below the range from which the system picks ports for others.
    let mut program = Program::start(&["--port", "4123"]);
    let url = program.hear()["url"].as_str().unwrap().to_owned();
    assert_eq!(url, "http://127.0.0.1:4123");
    program.input = None;

    let mut title = anthropic_request();
    title["tools"] = json!([]);
    assert_eq!(
        response(curl_at(&url, ANTHROPIC, &title).output().unwrap()).status,
        200
    );
}

#[test]
fn the_models_on_offer_go_in_as_a_line_too() {
    let mut program = Program::start(&[]);
    let url = program.hear()["url"].as_str().unwrap().to_owned();
    program.say(json!({"models": [{"id": "m-1", "context": 1000}, {"id": "m-2"}]}));

    let list = || {
        let mut curl = Command::new("curl");
        curl.arg("--silent").arg(format!("{url}/v1/models"));
        serde_json::from_slice::<Value>(&curl.output().unwrap().stdout).unwrap()
    };
    // The line is read on another thread.
    while list()["data"].is_null() {}
    assert_eq!(list()["data"][0]["context_length"], 1000);
    assert_eq!(list()["data"][1]["id"], "m-2");
}

#[test]
fn a_line_it_does_not_understand_ends_it_with_an_error() {
    let mut program = Program::start(&[]);
    program.hear();
    program.say(json!({"agent": {"steps": []}}));
    program.say(json!({"agnet": {"steps": []}}));

    assert_eq!(program.child.wait().unwrap().code(), Some(2));
    let error = std::io::read_to_string(program.child.stderr.take().unwrap()).unwrap();
    assert!(
        error.contains("line 2") && error.contains("agnet"),
        "{error}"
    );
}
