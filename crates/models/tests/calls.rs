//! One question and its answer over each protocol, and everything that can go wrong on the way.

mod common;

use std::{
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::{Shutdown, TcpListener, TcpStream},
    num::NonZeroU32,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use common::{
    PROMPT, PROTOCOLS, ask, ask_with, choices, chosen,
    desktop::{run_in, this_program},
    option, provider, provider_at, text,
};
use mia_domain::{OptionError, OptionKind, OptionValue};
use mia_models::{
    CallError, Cancel, Field, KeySource, Model, Protocol, Provider, Proxy, Usage, VALUE,
};
use mock_api::{Answer, Failure, Message, MockApi};
use serde_json::{Value, json};

/// Far more than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(20);

const SECOND: NonZeroU32 = NonZeroU32::new(1).unwrap();

#[test]
fn every_protocol_asks_one_question_and_reads_one_answer() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        let usage = mock_api::Usage {
            input: 200,
            cached: 1000,
            output: 210,
            reasoning: 90,
        };
        let answer = Answer::new()
            .think("Hm.")
            .text("Something, ")
            .text("说完了。");
        mock.plain.push(answer.usage(usage));

        let answer = ask(&provider(&mock, protocol)).unwrap();
        assert_eq!(answer.text, "Something, 说完了。", "{protocol:?}");
        assert_eq!(
            answer.usage,
            Usage {
                input: Some(1200),
                output: Some(300)
            },
            "{protocol:?}"
        );

        let request = mock.plain.requests().remove(0);
        assert_eq!(request.model, "m-1", "{protocol:?}");
        assert_eq!(
            request.messages,
            [
                Message::System("Be brief.".into()),
                Message::User("Say something.".into())
            ],
            "{protocol:?}"
        );
        assert!(!request.stream);
    }
}

#[test]
fn each_protocol_has_its_own_address_and_its_own_place_for_the_key() {
    let expected = [
        ("/v1/messages", "x-api-key", ""),
        ("/v1/responses", "authorization", "Bearer "),
        ("/v1/chat/completions", "authorization", "Bearer "),
        ("/v1beta/models/m-1:generateContent", "x-goog-api-key", ""),
    ];
    for (protocol, (path, header, prefix)) in PROTOCOLS.into_iter().zip(expected) {
        let mock = MockApi::start();
        let provider = with_some_key(provider(&mock, protocol));
        ask(&provider).unwrap();
        let http = mock.plain.requests().remove(0).http;
        assert_eq!(http.path, path);
        assert_eq!(http.headers[header], format!("{prefix}{}", some_key()));
    }
}

#[test]
fn what_a_call_sends_can_be_seen_before() {
    let choice = option(
        "speed",
        choices(&["low", "high"]),
        json!({"a": {"b": VALUE}}),
    );
    let mut model = Model::new("m/1");
    model.options.push(choice);
    let chosen = chosen(&[("speed", text("high"))]);
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        let provider = provider(&mock, protocol);
        let request = provider.request(&model, &chosen, &PROMPT).unwrap();
        assert_eq!(mock.plain.requests().len(), 0, "{protocol:?}");

        ask_with(&provider, &model, &chosen).unwrap();
        let sent = mock.plain.requests().remove(0).http;
        assert_eq!(request.url, format!("{}{}", mock.url(), sent.path));
        assert_eq!(request.body, sent.body, "{protocol:?}");
        assert_eq!(request.body["a"]["b"], "high", "{protocol:?}");
    }
}

/// The key in a variable that every test process has.
fn some_key() -> String {
    std::env::var("CARGO_PKG_NAME").unwrap()
}

fn with_some_key(mut provider: Provider) -> Provider {
    provider.key = KeySource::Environment("CARGO_PKG_NAME".into());
    provider
}

#[test]
fn extra_headers_are_sent_and_replace_those_of_mia() {
    let mock = MockApi::start();
    let mut provider = with_some_key(provider(&mock, Protocol::AnthropicMessages));
    provider.headers = [
        ("Anthropic-Version".into(), "2026-10-21".into()),
        ("X-Team".into(), "blue".into()),
    ]
    .into();
    ask(&provider).unwrap();
    let headers = mock.plain.requests().remove(0).http.headers;
    assert_eq!(headers["anthropic-version"], "2026-10-21");
    assert_eq!(headers["x-team"], "blue");
    assert_eq!(headers["x-api-key"], some_key());
}

#[test]
fn a_header_with_a_place_for_the_key_is_the_only_one_to_carry_it() {
    let mock = MockApi::start();
    let mut provider = with_some_key(provider(&mock, Protocol::AnthropicMessages));
    provider.headers = [("Authorization".into(), "Bearer {key}".into())].into();
    ask(&provider).unwrap();
    let headers = mock.plain.requests().remove(0).http.headers;
    assert_eq!(headers["authorization"], format!("Bearer {}", some_key()));
    assert!(!headers.contains_key("x-api-key"));
}

// Options

#[test]
fn an_option_of_any_kind_goes_where_its_description_says() {
    let mock = MockApi::start();
    let budget = OptionKind::Number {
        min: 0.0,
        max: 32768.0,
        step: 1.0,
    };
    let warmth = OptionKind::Number {
        min: 0.0,
        max: 2.0,
        step: 0.1,
    };
    let model = Model {
        options: vec![
            option(
                "effort",
                choices(&["low", "high"]),
                json!({"reasoning": {"effort": VALUE}}),
            ),
            option(
                "budget",
                budget,
                json!({"reasoning": {"max_tokens": VALUE}}),
            ),
            option("warmth", warmth, json!({"temperature": VALUE})),
            option(
                "thinking",
                OptionKind::Switch,
                json!({"enable_thinking": VALUE}),
            ),
            option(
                "fast",
                OptionKind::Switch,
                json!({"service_tier": "priority"}),
            ),
            option(
                "cheap",
                OptionKind::Switch,
                json!({"batch": {"wait": true}}),
            ),
            // Something mia has never heard of, with the value inside a list and a longer text.
            option(
                "zorp",
                OptionKind::Text,
                json!({"x_zorp": [{"mode": "zorp-{value}/2"}], "messages": null}),
            ),
        ],
        ..Model::new("m-1")
    };
    let values = chosen(&[
        ("effort", text("high")),
        ("budget", OptionValue::Number(2048.0)),
        ("warmth", OptionValue::Number(0.7)),
        ("thinking", OptionValue::Switch(false)),
        ("fast", OptionValue::Switch(true)),
        ("cheap", OptionValue::Switch(false)),
        ("zorp", text("\"δ\"")),
    ]);
    ask_with(&provider(&mock, Protocol::OpenAiChat), &model, &values).unwrap();

    assert_eq!(
        mock.plain.requests().remove(0).http.body,
        json!({
            "model": "m-1",
            "reasoning": {"effort": "high", "max_tokens": 2048},
            "temperature": 0.7,
            "enable_thinking": false,
            "service_tier": "priority",
            "x_zorp": [{"mode": "zorp-\"δ\"/2"}],
        })
    );
}

#[test]
fn an_option_reaches_every_protocol_beside_what_mia_sends() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        let model = Model {
            options: vec![option(
                "zorp",
                OptionKind::Text,
                json!({"zorp": {"a": VALUE}}),
            )],
            ..Model::new("m-1")
        };
        let values = chosen(&[("zorp", text("b"))]);
        ask_with(&provider(&mock, protocol), &model, &values).unwrap();
        let request = mock.plain.requests().remove(0);
        assert_eq!(request.options["zorp"], json!({"a": "b"}), "{protocol:?}");
        assert_eq!(request.messages.len(), 2);
    }
}

fn with_effort(default: Option<OptionValue>) -> Model {
    let mut effort = option(
        "effort",
        choices(&["low", "high"]),
        json!({"reasoning_effort": VALUE}),
    );
    effort.spec.default = default;
    Model {
        options: vec![effort],
        ..Model::new("m-1")
    }
}

#[test]
fn a_choice_beats_the_models_default_and_without_either_nothing_is_sent() {
    let mock = MockApi::start();
    let provider = provider(&mock, Protocol::OpenAiChat);
    let high = chosen(&[("effort", text("high"))]);
    for (model, values, expected) in [
        (with_effort(Some(text("low"))), &high, json!("high")),
        (with_effort(Some(text("low"))), &chosen(&[]), json!("low")),
        (with_effort(None), &chosen(&[]), Value::Null),
    ] {
        ask_with(&provider, &model, values).unwrap();
        let request = mock.plain.requests().pop().unwrap();
        assert_eq!(request.http.body["reasoning_effort"], expected);
    }
}

#[test]
fn a_value_that_cannot_work_is_reported_at_its_option_and_not_sent() {
    let mock = MockApi::start();
    let provider = provider(&mock, Protocol::OpenAiChat);
    for (values, option, error) in [
        (
            chosen(&[("effort", text("max"))]),
            "effort",
            OptionError::NotAChoice,
        ),
        (
            chosen(&[("speed", text("max"))]),
            "speed",
            OptionError::NoSuchOption,
        ),
    ] {
        let failed = ask_with(&provider, &with_effort(None), &values).unwrap_err();
        assert_eq!(failed.field(), Some(Field::Option(option.into())));
        let option = option.into();
        assert_eq!(failed, CallError::InvalidOption { option, error });
    }
    assert!(mock.plain.requests().is_empty());
}

#[test]
fn an_option_that_does_not_say_where_it_goes_is_reported() {
    let broken = |kind, request| Model {
        options: vec![option("zorp", kind, request)],
        ..Model::new("m-1")
    };
    let undeliverable = [CallError::Undeliverable("zorp".into())];
    for request in [json!({"zorp": 1}), json!(VALUE), json!([VALUE])] {
        assert_eq!(broken(OptionKind::Text, request).problems(), undeliverable);
    }
    assert_eq!(
        broken(OptionKind::Switch, json!(true)).problems(),
        undeliverable
    );
    assert_eq!(
        broken(OptionKind::Switch, json!({"zorp": 1})).problems(),
        []
    );
    assert_eq!(
        with_effort(Some(text("max"))).problems()[0].field(),
        Some(Field::Option("effort".into()))
    );
}

#[test]
fn an_option_the_provider_objects_to_is_named() {
    // Both answers are in the words of the real services.
    let openai = json!({"error": {"message": "Unsupported value", "type": "invalid_request_error",
                                  "param": "reasoning.effort", "code": "unsupported_value"}});
    let gemini = json!({"error": {"code": 400, "message": "Invalid value", "status": "INVALID_ARGUMENT",
        "details": [{"@type": "type.googleapis.com/google.rpc.BadRequest", "fieldViolations": [
            {"field": "generation_config.thinking_config.thinking_level", "description": "Invalid value"}]}]}});
    for (protocol, piece, answer) in [
        (
            Protocol::OpenAiResponses,
            json!({"reasoning": {"effort": VALUE}}),
            openai,
        ),
        (
            Protocol::Gemini,
            json!({"generationConfig": {"thinkingConfig": {"thinkingLevel": VALUE}}}),
            gemini,
        ),
    ] {
        let url = answer_once("400 Bad Request", "", &answer.to_string());
        let model = Model {
            options: vec![
                option("other", OptionKind::Text, json!({"other": VALUE})),
                option("effort", OptionKind::Text, piece),
            ],
            ..Model::new("m-1")
        };
        let values = chosen(&[("other", text("a")), ("effort", text("huge"))]);
        let error = ask_with(&provider_at(&url, protocol), &model, &values).unwrap_err();
        assert_eq!(
            error.field(),
            Some(Field::Option("effort".into())),
            "{error:?}"
        );
    }
}

// Failures

/// A server that gives this one answer, which the mock server would word differently.
fn answer_once(status: &str, headers: &str, body: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let answer = format!(
        "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        read_request(&stream);
        (&stream).write_all(answer.as_bytes()).unwrap();
    });
    url
}

fn speaks_no_http() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        read_request(&stream);
        (&stream)
            .write_all(b"SSH-2.0-OpenSSH_10.0\r\n\r\n")
            .unwrap();
    });
    url
}

/// Reads up to the end of the request, because hanging up earlier would reset the connection.
fn read_request(stream: &TcpStream) {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        if line.trim().is_empty() {
            break;
        }
    }
    reader.read_exact(&mut vec![0; length]).unwrap();
}

#[test]
fn a_refused_key_is_reported_at_the_key() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        mock.plain.push(Failure::new(401, "invalid x-api-key"));
        let error = ask(&provider(&mock, protocol)).unwrap_err();
        assert_eq!(error, CallError::KeyRefused("invalid x-api-key".into()));
        assert_eq!(error.field(), Some(Field::Key));
    }
}

#[test]
fn gemini_reports_a_wrong_key_as_a_bad_request() {
    let answer = json!({"error": {"code": 400, "message": "API key not valid.", "status": "INVALID_ARGUMENT",
        "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "API_KEY_INVALID"}]}});
    let url = answer_once("400 Bad Request", "", &answer.to_string());
    let error = ask(&provider_at(&url, Protocol::Gemini)).unwrap_err();
    assert_eq!(error, CallError::KeyRefused("API key not valid.".into()));
}

#[test]
fn a_missing_model_is_told_from_a_wrong_address_by_the_servers_list() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        mock.plain.always(Failure::new(404, "Not found"));
        let error = ask(&provider(&mock, protocol)).unwrap_err();
        assert_eq!(error.field(), Some(Field::Address), "{protocol:?}");
        assert!(error.to_string().contains(&mock.url()), "{error}");

        mock.offer([mock_api::Model::new("m-2")]);
        let error = ask(&provider(&mock, protocol)).unwrap_err();
        assert_eq!(error, CallError::NoSuchModel("Not found".into()));
        assert_eq!(error.field(), Some(Field::Model));
    }
}

fn with_retries(mut provider: Provider, retries: u8) -> Provider {
    provider.retries = retries;
    provider
}

#[test]
fn a_busy_server_is_asked_again_when_it_says_and_no_earlier() {
    let mock = MockApi::start();
    mock.plain
        .push(Failure::new(429, "Slow down").header("retry-after", "2"));
    let start = Instant::now();
    let answer = ask(&with_retries(provider(&mock, Protocol::OpenAiChat), 1));
    assert_eq!(answer.unwrap().text, "ok");
    assert!(start.elapsed() >= Duration::from_secs(2));
}

#[test]
fn a_server_that_names_no_time_is_asked_again_after_a_moment() {
    let mock = MockApi::start();
    mock.plain.push(Failure::new(429, "Slow down"));
    mock.plain.push(Failure::new(500, "Broken"));
    let answer = ask(&with_retries(provider(&mock, Protocol::Gemini), 2));
    assert_eq!(answer.unwrap().text, "ok");
    assert_eq!(mock.plain.requests().len(), 3);
}

#[test]
fn a_failure_that_lasts_is_reported_after_the_last_try() {
    let mock = MockApi::start();
    mock.plain.always(Failure::new(503, "Down for repairs"));
    let error = ask(&with_retries(provider(&mock, Protocol::Gemini), 1)).unwrap_err();
    let message = "Down for repairs".into();
    assert_eq!(
        error,
        CallError::ServerFailed {
            status: 503,
            message
        }
    );
    assert_eq!(error.field(), None);
    assert_eq!(mock.plain.requests().len(), 2);
}

#[test]
fn mia_gives_up_at_once_when_it_would_have_to_wait_longer_than_a_try_may_take() {
    let in_an_hour = jiff::Timestamp::now() + Duration::from_secs(3600);
    let date = jiff::fmt::rfc2822::DateTimePrinter::new()
        .timestamp_to_rfc9110_string(&in_an_hour)
        .unwrap();
    for (header, least) in [("3600", 3600), (&date, 3590)] {
        let mock = MockApi::start();
        mock.plain
            .push(Failure::new(429, "Come back later").header("retry-after", header));
        let start = Instant::now();
        let error = ask(&with_retries(provider(&mock, Protocol::OpenAiChat), 5)).unwrap_err();
        let CallError::RateLimited { retry_after, .. } = error else {
            panic!("{error:?}")
        };
        let retry_after = retry_after.unwrap().as_secs();
        assert!((least..=3600).contains(&retry_after), "{retry_after}");
        assert!(start.elapsed() < PATIENCE);
    }
}

#[test]
fn a_failure_without_a_word_of_explanation_shows_its_status() {
    // This is how the real OpenAI answers a wrong path.
    let url = answer_once("404 Not Found", "", "");
    let error = ask(&provider_at(&url, Protocol::OpenAiResponses)).unwrap_err();
    assert!(
        error.to_string().ends_with("/v1/responses: status 404"),
        "{error}"
    );
}

#[test]
fn what_cannot_pass_is_not_tried_again() {
    let mock = MockApi::start();
    mock.plain.push(Failure::new(400, "Too long"));
    let error = ask(&with_retries(provider(&mock, Protocol::OpenAiChat), 5)).unwrap_err();
    assert_eq!(
        error,
        CallError::Refused {
            status: 400,
            message: "Too long".into(),
            option: None
        }
    );
    assert_eq!(mock.plain.requests().len(), 1);
}

#[test]
fn half_an_answer_is_no_answer() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        mock.plain.push(Answer::new().text("The first half").cut());
        let error = ask(&provider(&mock, protocol)).unwrap_err();
        assert!(matches!(error, CallError::Broken(_)), "{error:?}");
    }
    let mock = MockApi::start();
    mock.plain.push(Answer::new().text("The first half").cut());
    let answer = ask(&with_retries(provider(&mock, Protocol::OpenAiChat), 1));
    assert_eq!(answer.unwrap().text, "ok");
}

#[test]
fn data_that_does_not_follow_the_protocol_is_reported() {
    for protocol in PROTOCOLS {
        let mock = MockApi::start();
        mock.plain.push(Answer::new().malformed());
        let error = ask(&provider(&mock, protocol)).unwrap_err();
        assert_eq!(error, CallError::WrongProtocol);

        for body in ["<html>Welcome</html>", "{\"hello\": \"world\"}", "[]"] {
            let url = answer_once("200 OK", "", body);
            let error = ask(&provider_at(&url, protocol)).unwrap_err();
            assert_eq!(error, CallError::WrongProtocol, "{body}");
        }
    }
}

#[test]
fn an_answer_that_stopped_early_is_not_passed_off_as_whole() {
    let usage = json!({"input_tokens": 1, "output_tokens": 1});
    let cases = [
        (
            Protocol::AnthropicMessages,
            json!({"content": [{"type": "text", "text": "Hal"}], "stop_reason": "max_tokens", "usage": usage}),
        ),
        (
            Protocol::OpenAiResponses,
            json!({"status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"},
                   "output": [{"type": "message", "content": [{"type": "output_text", "text": "Hal"}]}]}),
        ),
        (
            Protocol::OpenAiChat,
            json!({"choices": [{"message": {"content": "Hal"}, "finish_reason": "length"}]}),
        ),
        (
            Protocol::Gemini,
            json!({"candidates": [{"content": {"parts": [{"text": "Hal"}]}, "finishReason": "MAX_TOKENS"}]}),
        ),
    ];
    for (protocol, answer) in cases {
        let url = answer_once("200 OK", "", &answer.to_string());
        let error = ask(&provider_at(&url, protocol)).unwrap_err();
        assert_eq!(error, CallError::OutputLimit, "{protocol:?}");
    }
}

#[test]
fn servers_that_only_imitate_openai_are_understood() {
    for answer in [
        json!({"choices": [{"message": {"content": "ok", "refusal": ""}, "finish_reason": ""}]}),
        json!({"choices": [{"message": {"content": "ok"}, "finish_reason": "eos"}]}),
        json!({"choices": [{"message": {"content": [
            {"type": "thinking", "thinking": [{"type": "text", "text": "Hm."}]},
            {"type": "text", "text": "ok"}]}, "finish_reason": "stop"}]}),
    ] {
        let url = answer_once("200 OK", "", &answer.to_string());
        let answer = ask(&provider_at(&url, Protocol::OpenAiChat)).unwrap();
        assert_eq!(answer.text, "ok");
        assert_eq!(answer.usage, Usage::default());
    }
}

#[test]
fn anthropic_is_told_the_limit_it_insists_on() {
    let mock = MockApi::start();
    let provider = provider(&mock, Protocol::AnthropicMessages);
    for (output_limit, sent) in [(Some(64_000), 64_000), (None, 16_000)] {
        let model = Model {
            output_limit,
            ..Model::new("m-1")
        };
        ask_with(&provider, &model, &chosen(&[])).unwrap();
        let request = mock.plain.requests().pop().unwrap();
        assert_eq!(request.options["max_tokens"], sent);
    }
}

#[test]
fn a_model_that_declines_says_why() {
    let cases = [
        (
            Protocol::AnthropicMessages,
            json!({"content": [], "stop_reason": "refusal"}),
            "refusal",
        ),
        (
            Protocol::OpenAiResponses,
            json!({"status": "completed", "output": [{"type": "message", "content": [
                {"type": "refusal", "refusal": "I can't help with that."}]}]}),
            "I can't help with that.",
        ),
        (
            Protocol::OpenAiChat,
            json!({"choices": [{"message": {"content": null}, "finish_reason": "content_filter"}]}),
            "content_filter",
        ),
        (
            Protocol::OpenAiChat,
            json!({"choices": [{"message": {"content": null, "refusal": "No."}, "finish_reason": "stop"}]}),
            "No.",
        ),
        (
            Protocol::Gemini,
            json!({"promptFeedback": {"blockReason": "SAFETY"}}),
            "SAFETY",
        ),
    ];
    for (protocol, answer, reason) in cases {
        let url = answer_once("200 OK", "", &answer.to_string());
        let error = ask(&provider_at(&url, protocol)).unwrap_err();
        assert_eq!(error, CallError::NoText(reason.into()), "{protocol:?}");
    }
    let mock = MockApi::start();
    mock.plain.push(Answer::new());
    let error = ask(&provider(&mock, Protocol::OpenAiChat)).unwrap_err();
    assert!(matches!(error, CallError::NoText(_)));
}

#[test]
fn a_server_that_takes_too_long_is_given_up() {
    let mock = MockApi::start();
    mock.plain.push(Answer::new().text("a").hold("never"));
    let mut provider = with_retries(provider(&mock, Protocol::OpenAiChat), 5);
    provider.timeout = SECOND;
    let error = ask(&provider).unwrap_err();
    assert_eq!(error, CallError::TimedOut { seconds: 1 });
    assert_eq!(error.field(), Some(Field::Timeout));
    assert_eq!(mock.plain.requests().len(), 1);
}

#[test]
fn a_server_that_is_not_there_is_reported_at_the_address() {
    let nobody = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    for (url, host) in [
        (format!("http://{nobody}"), "127.0.0.1"),
        ("http://mia.invalid".into(), "mia.invalid"),
        (speaks_no_http(), "127.0.0.1"),
    ] {
        let error = ask(&provider_at(&url, Protocol::OpenAiChat)).unwrap_err();
        assert_eq!(error.field(), Some(Field::Address));
        assert!(matches!(error, CallError::Unreachable { host: h, .. } if h == host));
    }
}

#[test]
fn a_redirect_is_reported_and_the_key_stays_at_home() {
    let elsewhere = MockApi::start();
    let place = format!("{}/v1/chat/completions", elsewhere.url());
    for status in ["301 Moved", "302 Found", "307 Temporary", "308 Permanent"] {
        let url = answer_once(status, &format!("location: {place}\r\n"), "");
        let error = ask(&with_some_key(provider_at(&url, Protocol::OpenAiChat))).unwrap_err();
        assert_eq!(error, CallError::Moved(place.clone()));
        assert_eq!(error.field(), Some(Field::Address));
    }
    assert!(elsewhere.wait_for(0).is_empty());
}

// Cancelling

#[test]
fn a_cancelled_call_hangs_up_at_once() {
    let mock = MockApi::start();
    mock.plain.push(Answer::new().hold("never"));
    let provider = with_retries(provider(&mock, Protocol::OpenAiChat), 5);
    let cancel = Cancel::new();
    let (sender, result) = mpsc::channel();
    let call = thread::spawn({
        let cancel = cancel.clone();
        move || {
            let model = Model::new("m-1");
            sender.send(provider.ask(&model, &chosen(&[]), &PROMPT, &cancel))
        }
    });
    assert_eq!(mock.plain.wait_for(1).len(), 1);
    cancel.cancel();
    assert_eq!(
        result.recv_timeout(PATIENCE).unwrap(),
        Err(CallError::Cancelled)
    );
    call.join().unwrap().unwrap();
    assert_eq!(mock.plain.requests().len(), 1);
}

#[test]
fn a_call_can_be_cancelled_before_it_starts_and_between_two_tries() {
    let mock = MockApi::start();
    let provider = with_retries(provider(&mock, Protocol::OpenAiChat), 1);
    let model = Model::new("m-1");
    let cancel = Cancel::new();
    cancel.cancel();
    let result = provider.ask(&model, &chosen(&[]), &PROMPT, &cancel);
    assert_eq!(result, Err(CallError::Cancelled));
    assert!(mock.plain.requests().is_empty());

    mock.plain
        .push(Failure::new(429, "Slow down").header("retry-after", "50"));
    let cancel = Cancel::new();
    let start = Instant::now();
    thread::scope(|threads| {
        threads.spawn(|| {
            mock.plain.wait_for(1);
            cancel.cancel();
        });
        let result = provider.ask(&model, &chosen(&[]), &PROMPT, &cancel);
        assert_eq!(result, Err(CallError::Cancelled));
    });
    assert!(start.elapsed() < PATIENCE);
}

// Proxies

/// A proxy that connects to wherever it is asked to, and reports where that was.
fn proxy() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (sender, targets) = mpsc::channel();
    thread::spawn(move || {
        for client in listener.incoming() {
            let client = client.unwrap();
            let mut reader = BufReader::new(client.try_clone().unwrap());
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                reader.read_line(&mut request).unwrap();
            }
            let target = request.split(' ').nth(1).unwrap().to_owned();
            sender.send(request).unwrap();
            let Ok(server) = TcpStream::connect(target) else {
                (&client)
                    .write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n")
                    .unwrap();
                continue;
            };
            (&client).write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            let (mut from, mut to) = (server.try_clone().unwrap(), client.try_clone().unwrap());
            thread::spawn(move || {
                let _ = std::io::copy(&mut from, &mut to);
                let _ = to.shutdown(Shutdown::Both);
            });
            thread::spawn(move || std::io::copy(&mut reader, &mut &server));
        }
    });
    (address, targets)
}

#[test]
fn a_call_goes_through_the_proxy_it_is_told_to_use() {
    let mock = MockApi::start();
    let (address, targets) = proxy();
    let mut provider = provider(&mock, Protocol::OpenAiChat);
    provider.proxy = Proxy::Address(format!("http://{address}"));
    assert_eq!(ask(&provider).unwrap().text, "ok");
    let target = targets.recv_timeout(PATIENCE).unwrap();
    let server = mock.url().replace("http://", "");
    assert!(
        target.starts_with(&format!("CONNECT {server} ")),
        "{target}"
    );
}

#[test]
fn a_proxy_that_makes_no_connection_is_reported_as_the_proxy() {
    let nobody = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let (address, _targets) = proxy();
    let mock = MockApi::start();
    for (proxy, server) in [
        (format!("socks5://{nobody}"), mock.url()),
        (format!("http://{nobody}"), mock.url()),
        (format!("http://{address}"), format!("http://{nobody}")),
    ] {
        let mut provider = provider_at(&server, Protocol::OpenAiChat);
        provider.proxy = Proxy::Address(proxy);
        let error = ask(&provider).unwrap_err();
        assert!(matches!(error, CallError::ProxyFailed { .. }), "{error:?}");
        assert_eq!(error.field(), Some(Field::Proxy));
    }
}

#[test]
fn the_environments_proxy_is_used_only_when_the_provider_says_so() {
    let (address, targets) = proxy();
    let mut program = this_program();
    program.env("HTTPS_PROXY", format!("http://user:hunter2@{address}"));
    run_in(&mut program, "ask_with_and_without_the_environments_proxy");
    let request = targets.recv_timeout(PATIENCE).unwrap();
    // "user:hunter2"
    assert!(request.contains("Basic dXNlcjpodW50ZXIy"), "{request}");
    assert!(targets.try_recv().is_err());
}

#[test]
#[ignore = "started by another test"]
fn ask_with_and_without_the_environments_proxy() {
    let mock = MockApi::start();
    let mut provider = provider(&mock, Protocol::OpenAiChat);
    ask(&provider).unwrap();
    provider.proxy = Proxy::Environment;
    ask(&provider).unwrap();
}

// Encryption

#[test]
fn a_server_is_trusted_if_the_system_trusts_its_certificate() {
    let folder = tempfile::tempdir().unwrap();
    let certificate = folder.path().join("certificate.pem");
    let key = folder.path().join("key.pem");
    let made = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
        ])
        .args([
            "-nodes",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=DNS:localhost",
        ])
        .args(["-addext", "basicConstraints=critical,CA:FALSE"])
        .arg("-keyout")
        .arg(&key)
        .arg("-out")
        .arg(&certificate)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");

    let mut program = this_program();
    program.env("MIA_TEST_KEY_FILE", &key);
    program.env("MIA_TEST_CERTIFICATE", &certificate);
    run_in(&mut program, "ask_a_server_with_an_unknown_certificate");
    program = this_program();
    program.env("MIA_TEST_KEY_FILE", &key);
    program.env("MIA_TEST_CERTIFICATE", &certificate);
    program.env("SSL_CERT_FILE", &certificate);
    run_in(&mut program, "ask_a_server_with_a_known_certificate");
}

/// A server that decrypts what it gets and passes it on to the mock server.
fn encrypted(mock: &MockApi) -> (std::process::Child, String) {
    let script = "
        const [fs, net, tls] = ['fs', 'net', 'tls'].map(require), { env } = process;
        const files = { key: fs.readFileSync(env.MIA_TEST_KEY_FILE), cert: fs.readFileSync(env.MIA_TEST_CERTIFICATE) };
        const server = tls.createServer(files, client => {
            const mock = net.connect(process.argv[1], '127.0.0.1');
            client.pipe(mock).pipe(client);
            client.on('error', () => {});
        });
        server.on('tlsClientError', () => {});
        server.listen(0, '127.0.0.1', () => console.log(server.address().port));
    ";
    let port = mock.url().rsplit(':').next().unwrap().to_owned();
    let mut child = std::process::Command::new("node")
        .args(["-e", script, &port])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    (child, format!("https://localhost:{}", line.trim()))
}

#[test]
#[ignore = "started by another test"]
fn ask_a_server_with_an_unknown_certificate() {
    let mock = MockApi::start();
    let (mut server, url) = encrypted(&mock);
    let error = ask(&provider_at(&url, Protocol::OpenAiChat)).unwrap_err();
    server.kill().unwrap();
    server.wait().unwrap();
    assert_eq!(error.field(), Some(Field::Address));
    assert!(error.to_string().contains("certificate"), "{error}");
    assert!(mock.wait_for(0).is_empty());
}

#[test]
#[ignore = "started by another test"]
fn ask_a_server_with_a_known_certificate() {
    let mock = MockApi::start();
    let (mut server, url) = encrypted(&mock);
    let answer = ask(&provider_at(&url, Protocol::OpenAiChat));
    server.kill().unwrap();
    server.wait().unwrap();
    assert_eq!(answer.unwrap().text, "ok");
}

// Settings

#[test]
fn addresses_and_headers_that_cannot_work_are_reported_without_a_call() {
    let base = || provider_at("http://localhost", Protocol::OpenAiChat);
    assert_eq!(base().problems(), []);
    for address in [
        "",
        "localhost",
        "ftp://localhost",
        "http://",
        "http://a?b=c",
        "http://localhost:80a",
        "a b",
    ] {
        let provider = Provider {
            base_url: address.into(),
            ..base()
        };
        assert_eq!(
            provider.problems(),
            [CallError::InvalidAddress],
            "{address}"
        );
        assert_eq!(ask(&provider), Err(CallError::InvalidAddress));
    }
    let provider = Provider {
        headers: [
            ("a b".into(), "c".into()),
            ("x-ok".into(), "c".into()),
            ("x-line".into(), "a\nb".into()),
        ]
        .into(),
        proxy: Proxy::Address("ftp://localhost".into()),
        ..base()
    };
    assert_eq!(
        provider.problems(),
        [
            CallError::InvalidHeader("a b".into()),
            CallError::InvalidHeader("x-line".into()),
            CallError::InvalidProxy
        ]
    );
    for address in ["", "localhost:port", "http://a:b:c"] {
        let provider = Provider {
            proxy: Proxy::Address(address.into()),
            ..base()
        };
        assert_eq!(provider.problems(), [CallError::InvalidProxy], "{address}");
    }
}

#[test]
fn secrets_that_would_be_stored_with_the_settings_are_refused() {
    let provider = Provider {
        base_url: "https://me:hunter2@localhost".into(),
        headers: [("Authorization".into(), "Bearer hunter2".into())].into(),
        proxy: Proxy::Address("http://me:hunter2@localhost:8080".into()),
        ..provider_at("", Protocol::OpenAiChat)
    };
    let problems = provider.problems();
    assert_eq!(
        problems,
        [
            CallError::Exposed(Field::Address),
            CallError::Exposed(Field::Header("Authorization".into())),
            CallError::Exposed(Field::Proxy)
        ]
    );
    for problem in &problems {
        assert!(!problem.to_string().contains("hunter2"));
    }
    assert_eq!(ask(&provider), Err(problems[0].clone()));
}

// The test call

#[test]
fn a_test_makes_one_call_and_says_how_long_it_took() {
    let mock = MockApi::start();
    let provider = with_retries(provider(&mock, Protocol::OpenAiChat), 5);
    let model = with_effort(None);
    let high = chosen(&[("effort", text("high"))]);
    mock.plain
        .push(Answer::new().pause(Duration::from_millis(200)).text("ok"));
    let time = provider.test(&model, &high, &Cancel::new()).unwrap();
    assert!((Duration::from_millis(200)..PATIENCE).contains(&time));
    let request = mock.plain.requests().remove(0);
    assert_eq!(request.options["reasoning_effort"], "high");

    mock.plain.push(Failure::new(500, "Broken"));
    let error = provider.test(&model, &high, &Cancel::new()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the provider has a problem (status 500): Broken"
    );
    assert_eq!(mock.plain.requests().len(), 2);
}
