//! What a test can make the server do, seen from outside.

mod common;

use std::{
    io::{BufRead as _, BufReader, Read as _},
    process::Command,
    time::{Duration, Instant},
};

use common::{ANTHROPIC, Response, anthropic_request, curl, post, response};
use mock_api::{Answer, Failure, MockApi, Received, Usage};
use serde_json::{Value, json};

/// All text in a response, streamed or not.
fn text(response: &Response) -> String {
    let whole = response.data[0]["content"][0]["text"].as_str();
    let chunks = response
        .data
        .iter()
        .filter_map(|event| event["delta"]["text"].as_str());
    whole.into_iter().chain(chunks).collect()
}

fn ask(mock: &MockApi) -> Response {
    post(mock, ANTHROPIC, &anthropic_request())
}

/// The request with some fields replaced.
fn request_with(changes: Value) -> Value {
    let mut request = anthropic_request();
    request
        .as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    request
}

#[test]
fn replies_are_handed_out_in_order_and_a_missing_one_is_reported() {
    let mock = MockApi::start();
    mock.agent.push(Answer::new().text("first"));
    mock.agent.push(Answer::new().text("second"));

    assert_eq!(text(&ask(&mock)), "first");
    assert_eq!(text(&ask(&mock)), "second");
    let unscripted = ask(&mock);
    assert_eq!(unscripted.status, 451);
    assert_eq!(
        unscripted.data[0]["error"]["message"],
        "The mock API has no reply left for this request"
    );
}

#[test]
fn a_reply_for_some_words_waits_for_a_request_that_mentions_them() {
    let mock = MockApi::start();
    mock.agent
        .push_for("parser", Answer::new().text("about the parser"));
    mock.agent.push(Answer::new().text("about anything"));
    let ask = |words: &str| {
        let messages = json!([{"role": "user", "content": words}]);
        text(&post(
            &mock,
            ANTHROPIC,
            &request_with(json!({"messages": messages})),
        ))
    };

    assert_eq!(ask("Fix the manual"), "about anything");
    assert_eq!(ask("Fix the parser"), "about the parser");
}

#[test]
fn a_standing_reply_answers_whatever_the_queue_does_not() {
    let mock = MockApi::start();
    mock.agent.always(Failure::new(500, "Down"));
    mock.agent.push(Answer::new().text("up for once"));

    assert_eq!(text(&ask(&mock)), "up for once");
    assert_eq!(ask(&mock).status, 500);
    assert_eq!(ask(&mock).status, 500);
}

#[test]
fn a_responder_answers_from_what_is_asked_and_leaves_the_rest_to_the_queue() {
    let mock = MockApi::start();
    mock.agent.push(Answer::new().text("from the queue"));
    mock.agent.respond(|request| {
        request
            .mentions("retry")
            .then(|| Answer::new().text("from the responder").into())
    });
    let ask_with = |words: &str| {
        let messages = json!([{"role": "user", "content": words}]);
        text(&post(
            &mock,
            ANTHROPIC,
            &request_with(json!({"messages": messages})),
        ))
    };

    assert_eq!(ask_with("retry now"), "from the responder");
    assert_eq!(ask_with("retry again"), "from the responder");
    assert_eq!(ask_with("other"), "from the queue");
}

#[test]
fn a_request_without_tools_leaves_the_agents_replies_alone() {
    let mock = MockApi::start();
    mock.agent.push(Answer::new().text("for the agent"));
    let title = request_with(json!({"tools": []}));

    assert_eq!(text(&post(&mock, ANTHROPIC, &title)), "ok");
    mock.plain.push(Answer::new().text("A title"));
    assert_eq!(text(&post(&mock, ANTHROPIC, &title)), "A title");
    assert_eq!(text(&ask(&mock)), "for the agent");

    assert_eq!(mock.plain.requests().len(), 2);
    assert_eq!(mock.agent.requests().len(), 1);
}

#[test]
fn a_failure_has_its_status_message_and_headers() {
    let mock = MockApi::start();
    mock.agent
        .push(Failure::new(429, "Slow down").header("retry-after", "7"));

    let output = curl(&mock, ANTHROPIC, &anthropic_request())
        .args(["--write-out", "\n%header{retry-after}\n%{http_code}"])
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<_> = text.lines().collect();

    let error: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(
        error,
        json!({"type": "error", "error": {"type": "rate_limit_error", "message": "Slow down"}})
    );
    assert_eq!(lines[1..], ["7", "429"]);
}

#[test]
fn a_cut_stream_ends_after_its_chunks_without_a_proper_end() {
    let mock = MockApi::start();
    mock.agent
        .push(Answer::new().text("Half ").text("a sen").cut());

    let response = ask(&mock);

    assert_eq!(text(&response), "Half a sen");
    assert!(!response.complete);
    assert_ne!(response.data.last().unwrap()["type"], "message_stop");
}

#[test]
fn malformed_data_arrives_between_well_formed_chunks() {
    let mock = MockApi::start();
    mock.agent
        .push(Answer::new().text("before ").malformed().text("after"));

    let response = ask(&mock);

    assert!(response.data.contains(&json!("{\"oops")));
    assert_eq!(text(&response), "before after");
    assert!(response.complete);
}

#[test]
fn a_held_answer_goes_on_when_the_test_releases_it() {
    let mock = MockApi::start();
    mock.agent.push(
        Answer::new()
            .text("Working")
            .hold("steered")
            .text(" and done"),
    );
    mock.agent.push(Answer::new().text("meanwhile"));

    let mut held = curl(&mock, ANTHROPIC, &anthropic_request())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(held.stdout.take().unwrap());
    let mut seen = String::new();
    while !seen.contains("Working") {
        assert_ne!(
            output.read_line(&mut seen).unwrap(),
            0,
            "ended early: {seen}"
        );
    }

    assert_eq!(text(&ask(&mock)), "meanwhile");
    assert!(
        held.try_wait().unwrap().is_none(),
        "the held answer has ended"
    );
    mock.release("steered");
    output.read_to_string(&mut seen).unwrap();
    assert!(
        seen.contains(" and done") && seen.contains("message_stop"),
        "{seen}"
    );
    held.wait().unwrap();
}

#[test]
fn a_pause_delays_the_next_step() {
    let mock = MockApi::start();
    mock.agent.push(
        Answer::new()
            .text("a")
            .pause(Duration::from_millis(120))
            .text("b"),
    );

    let start = Instant::now();
    assert_eq!(text(&ask(&mock)), "ab");
    assert!(start.elapsed() >= Duration::from_millis(120));
}

#[test]
fn a_request_that_wants_no_stream_gets_the_whole_answer_at_once() {
    let mock = MockApi::start();
    let request = request_with(json!({"stream": false}));
    mock.agent.push(Answer::new().text("one ").text("piece"));
    let whole = post(&mock, ANTHROPIC, &request);
    assert_eq!(whole.data.len(), 1);
    assert_eq!(text(&whole), "one piece");
    assert!(whole.complete);

    mock.agent.push(Answer::new().text("never whole").cut());
    assert!(!post(&mock, ANTHROPIC, &request).complete);

    mock.agent.push(Answer::new().malformed());
    let malformed = post(&mock, ANTHROPIC, &request);
    assert!(malformed.data[0].is_string(), "{:?}", malformed.data);
}

#[test]
fn token_counts_are_those_the_test_set() {
    let mock = MockApi::start();
    let usage = Usage {
        input: 200,
        cached: 1000,
        output: 210,
        reasoning: 90,
    };
    mock.agent.push(Answer::new().text("Hi").usage(usage));

    let events = ask(&mock).data;

    let start = &events[0]["message"]["usage"];
    assert_eq!(
        (&start["input_tokens"], &start["cache_read_input_tokens"]),
        (&json!(200), &json!(1000))
    );
    let end = events
        .iter()
        .find(|event| event["type"] == "message_delta")
        .unwrap();
    assert_eq!(end["usage"]["output_tokens"], 300);
}

#[test]
fn every_other_request_is_recorded_too() {
    let mock = MockApi::start();
    let count = post(&mock, "/v1/messages/count_tokens", &json!({"messages": []}));
    assert_eq!(count.data, [json!({"input_tokens": 100})]);
    let count = post(
        &mock,
        "/v1beta/models/gemini-4-neon:countTokens",
        &json!({"contents": []}),
    );
    assert_eq!(count.data, [json!({"totalTokens": 100})]);
    assert_eq!(post(&mock, "/v1/elsewhere", &json!({})).status, 404);

    let probe = Command::new("curl")
        .args([
            "--silent",
            "--fail",
            "--head",
            &format!("{}/api/hello", mock.url()),
        ])
        .output()
        .unwrap();
    assert!(probe.status.success());

    let paths: Vec<_> = mock
        .wait_for(4)
        .iter()
        .map(|received| match received {
            Received::Other(http) => format!("{} {}", http.method, http.path),
            _ => panic!("asked for an answer: {received:?}"),
        })
        .collect();
    assert_eq!(
        paths,
        [
            "POST /v1/messages/count_tokens",
            "POST /v1beta/models/gemini-4-neon:countTokens",
            "POST /v1/elsewhere",
            "HEAD /api/hello",
        ]
    );
}

#[test]
fn a_websocket_is_refused_so_that_the_client_falls_back_to_http() {
    let mock = MockApi::start();
    let output = Command::new("curl")
        .args(["--silent", "--write-out", "%{http_code}", "--http1.1"])
        .args([
            "--header",
            "Connection: Upgrade",
            "--header",
            "Upgrade: websocket",
        ])
        .arg(format!("{}/v1/responses", mock.url()))
        .output()
        .unwrap();
    assert!(output.stdout.ends_with(b"426"));
}

#[test]
fn a_body_sent_in_chunks_is_read_whole() {
    let mock = MockApi::start();
    mock.agent.push(Answer::new().text("Hi"));
    let output = curl(&mock, ANTHROPIC, &anthropic_request())
        .args(["--header", "Transfer-Encoding: chunked"])
        .output()
        .unwrap();
    assert_eq!(text(&response(output)), "Hi");
    assert_eq!(mock.agent.requests()[0].model, "claude-opus-5-6");
}

#[test]
fn a_dropped_server_ends_held_answers() {
    let mock = MockApi::start();
    mock.agent.push(Answer::new().text("Working").hold("never"));
    let held = curl(&mock, ANTHROPIC, &anthropic_request())
        .spawn()
        .unwrap();
    mock.agent.wait_for(1);

    drop(mock);

    assert!(!held.wait_with_output().unwrap().status.success());
}
