//! The lists of models, compared with what the providers document and OpenRouter's list holds.

mod common;

use std::process::{Command, Stdio};

use common::{Response, response};
use mock_api::{MockApi, Model, Received};
use serde_json::{Value, json};

const ANTHROPIC: &str = "anthropic-version: 2023-06-01";
const GEMINI: &str = "x-goog-api-key: dummy";
const OPENAI: &str = "authorization: Bearer dummy";

fn get(mock: &MockApi, path: &str, header: &str) -> Response {
    let mut curl = Command::new("curl");
    curl.args(["--silent", "--write-out", "\n%{http_code}"])
        .args(["--header", header])
        .arg(mock.url() + path)
        .stdout(Stdio::piped());
    response(curl.output().expect("curl runs"))
}

fn list(mock: &MockApi, path: &str, header: &str) -> Value {
    let mut response = get(mock, path, header);
    assert_eq!(response.status, 200);
    response.data.remove(0)
}

fn known() -> Model {
    Model::new("m-1")
        .name("Model One")
        .context(200_000)
        .output(64_000)
        .images(true)
        .efforts(&["low", "high"])
}

#[test]
fn a_server_that_was_told_of_no_models_has_no_list() {
    let mock = MockApi::start();
    assert_eq!(get(&mock, "/v1/models", OPENAI).status, 404);
}

#[test]
fn anthropic_lists_limits_and_capabilities() {
    let mock = MockApi::start();
    mock.offer([known(), Model::new("m-2")]);
    let list = list(&mock, "/v1/models", ANTHROPIC);

    let first = &list["data"][0];
    assert_eq!(first["type"], "model");
    assert_eq!(first["id"], "m-1");
    assert_eq!(first["display_name"], "Model One");
    assert_eq!(first["max_input_tokens"], 200_000);
    assert_eq!(first["max_tokens"], 64_000);
    assert_eq!(
        first["capabilities"],
        json!({
            "effort": {"supported": true, "low": {"supported": true}, "medium": {"supported": false},
                       "high": {"supported": true}, "xhigh": {"supported": false}, "max": {"supported": false}},
            "image_input": {"supported": true},
            "thinking": {"supported": true},
        })
    );
    assert_eq!(list["data"][1]["capabilities"], Value::Null);
    assert_eq!(list["data"][1]["max_tokens"], Value::Null);
    assert_eq!(
        (&list["first_id"], &list["last_id"], &list["has_more"]),
        (&json!("m-1"), &json!("m-2"), &json!(false))
    );
}

#[test]
fn openai_lists_ids_and_what_compatible_servers_add() {
    let mock = MockApi::start();
    mock.offer([Model::new("m-2"), known()]);
    let list = list(&mock, "/v1/models", OPENAI);

    assert_eq!(
        list["data"][0],
        json!({"id": "m-2", "object": "model", "created": 0, "owned_by": "mock"})
    );
    assert_eq!(
        list["data"][1],
        json!({"id": "m-1", "object": "model", "created": 0, "owned_by": "mock",
               "name": "Model One", "context_length": 200_000,
               "top_provider": {"max_completion_tokens": 64_000},
               "architecture": {"input_modalities": ["text", "image"]},
               "reasoning": {"supported_efforts": ["low", "high"]}})
    );
    assert_eq!(list["object"], "list");
}

#[test]
fn gemini_lists_limits_and_whether_a_model_thinks() {
    let mock = MockApi::start();
    mock.offer([known(), Model::new("m-2")]);
    let list = list(&mock, "/v1beta/models", GEMINI);

    assert_eq!(
        list,
        json!({"models": [
            {"name": "models/m-1", "displayName": "Model One", "inputTokenLimit": 200_000,
             "outputTokenLimit": 64_000, "thinking": true,
             "supportedGenerationMethods": ["generateContent"]},
            {"name": "models/m-2", "supportedGenerationMethods": ["generateContent"]},
        ]})
    );
}

#[test]
fn long_lists_come_in_pages() {
    let mock = MockApi::start();
    mock.offer((0..25).map(|n| Model::new(format!("m-{n}"))));

    let first = list(&mock, "/v1/models", ANTHROPIC);
    assert_eq!(first["data"].as_array().unwrap().len(), 20);
    assert_eq!(first["has_more"], true);
    let rest = list(&mock, "/v1/models?limit=9&after_id=m-19", ANTHROPIC);
    assert_eq!(rest["data"][0]["id"], "m-20");
    assert_eq!(rest["has_more"], false);

    let first = list(&mock, "/v1beta/models?pageSize=20", GEMINI);
    let token = first["nextPageToken"].as_str().unwrap().replace('=', "%3D");
    let rest = list(&mock, &format!("/v1beta/models?pageToken={token}"), GEMINI);
    assert_eq!(rest["models"][0]["name"], "models/m-20");
    assert_eq!(rest["nextPageToken"], Value::Null);
}

#[test]
fn asking_for_the_list_is_recorded() {
    let mock = MockApi::start();
    mock.offer([known()]);
    get(&mock, "/v1/models", ANTHROPIC);
    let received = mock.wait_for(1);
    assert!(matches!(&received[..], [Received::Other(http)] if http.path == "/v1/models"));
}
