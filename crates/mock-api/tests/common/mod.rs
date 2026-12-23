//! A client that is not ours, `curl`, and requests as the real CLIs send them.
#![allow(dead_code, reason = "each test program uses a part of this")]

use std::process::{Command, Output, Stdio};

use mock_api::MockApi;
use serde_json::{Value, json};

/// What `curl` made of a response.
pub struct Response {
    pub status: u16,
    /// The events of a stream, or the one JSON document of any other response. Data that is not
    /// JSON is kept as a string.
    pub data: Vec<Value>,
    /// Whether the response ended the way HTTP says it must.
    pub complete: bool,
}

/// `curl` posting this body, with further arguments still to be added.
pub fn curl(mock: &MockApi, path: &str, body: &Value) -> Command {
    curl_at(&mock.url(), path, body)
}

pub fn curl_at(url: &str, path: &str, body: &Value) -> Command {
    let mut curl = Command::new("curl");
    curl.args([
        "--silent",
        "--no-buffer",
        "--data-binary",
        &body.to_string(),
    ])
    .args(["--write-out", "\n%{http_code}"])
    .arg(format!("{url}{path}"))
    .stdout(Stdio::piped());
    curl
}

pub fn response(output: Output) -> Response {
    let text = String::from_utf8(output.stdout).expect("the response is text");
    let (text, status) = text
        .rsplit_once('\n')
        .expect("curl writes the status at the end");
    let parse = |data: &str| serde_json::from_str(data).unwrap_or_else(|_| json!(data));
    let data = if text.starts_with('{') {
        vec![parse(text)]
    } else {
        text.lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(parse)
            .collect()
    };
    Response {
        status: status.parse().unwrap(),
        data,
        complete: output.status.success(),
    }
}

pub fn post(mock: &MockApi, path: &str, body: &Value) -> Response {
    response(curl(mock, path, body).output().expect("curl runs"))
}

/// Replaces the ids, which differ from run to run.
pub fn without_ids(mut events: Vec<Value>) -> Vec<Value> {
    fn clear(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                for (key, value) in fields {
                    match key.as_str() {
                        "id" | "item_id" | "call_id" | "responseId" => *value = json!("<id>"),
                        _ => clear(value),
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(clear),
            _ => {}
        }
    }
    events.iter_mut().for_each(clear);
    events
}

pub const ANTHROPIC: &str = "/v1/messages?beta=true";

/// A request that offers a tool, as Claude Code sends it for every step of its work.
pub fn anthropic_request() -> Value {
    json!({
        "model": "claude-opus-5-6", "stream": true, "max_tokens": 128000,
        "tools": [{"name": "Write", "input_schema": {"type": "object"}}],
        "messages": [{"role": "user", "content": "Say something."}],
    })
}
