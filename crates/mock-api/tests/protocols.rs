//! The wire formats, compared with what the real CLIs were recorded to accept and send.

mod common;

use common::{ANTHROPIC, anthropic_request, post, without_ids};
use mock_api::{Answer, Failure, Message, MockApi, Request, Usage};
use serde_json::{Value, json};

/// Posts a request that offers tools and returns the events of the streamed answer.
fn events(answer: Answer, path: &str, request: &Value) -> Vec<Value> {
    let mock = MockApi::start();
    mock.agent.push(answer);
    let response = post(&mock, path, request);
    assert!(response.complete);
    without_ids(response.data)
}

/// The one JSON document that comes back from a request without a stream.
fn document(answer: Answer, path: &str, request: &Value) -> Value {
    events(answer, path, request).remove(0)
}

/// How the server understood a request that offers tools.
fn recorded(path: &str, request: &Value) -> Request {
    let mock = MockApi::start();
    post(&mock, path, request);
    mock.agent.requests().remove(0)
}

fn error(failure: Failure, path: &str, request: &Value) -> Value {
    let mock = MockApi::start();
    mock.agent.push(failure);
    post(&mock, path, request).data.remove(0)
}

fn call(name: &str, arguments: Value) -> Message {
    Message::Call {
        name: name.into(),
        arguments,
    }
}

const USAGE: Usage = Usage {
    input: 200,
    cached: 1000,
    output: 210,
    reasoning: 90,
};

#[test]
fn anthropic_streams_reasoning_and_text_as_recorded() {
    let answer = Answer::new()
        .think("Thinking about it.")
        .text("This ")
        .text("reply ");
    assert_eq!(
        events(answer, ANTHROPIC, &anthropic_request()),
        [
            json!({"type": "message_start", "message": {
                "id": "<id>", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
                "content": [], "stop_reason": null, "stop_sequence": null,
                "usage": {"input_tokens": 100, "cache_creation_input_tokens": 0,
                          "cache_read_input_tokens": 0, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0,
                   "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
            json!({"type": "content_block_delta", "index": 0,
                   "delta": {"type": "thinking_delta", "thinking": "Thinking about it."}}),
            json!({"type": "content_block_delta", "index": 0,
                   "delta": {"type": "signature_delta", "signature": "bW9jaw=="}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "content_block_start", "index": 1,
                   "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 1,
                   "delta": {"type": "text_delta", "text": "This "}}),
            json!({"type": "content_block_delta", "index": 1,
                   "delta": {"type": "text_delta", "text": "reply "}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null},
                   "usage": {"output_tokens": 25}}),
            json!({"type": "message_stop"}),
        ]
    );
}

#[test]
fn anthropic_calls_a_tool_as_recorded() {
    let arguments = json!({"file_path": "/work/hello.txt", "content": "written by the agent\n"});
    let events = events(
        Answer::new().call("Write", arguments.clone()),
        ANTHROPIC,
        &anthropic_request(),
    );

    assert_eq!(
        events[1],
        json!({"type": "content_block_start", "index": 0,
               "content_block": {"type": "tool_use", "id": "<id>", "name": "Write", "input": {}}})
    );
    let deltas = events
        .iter()
        .filter_map(|event| event["delta"]["partial_json"].as_str());
    assert_eq!(
        serde_json::from_str::<Value>(&deltas.collect::<String>()).unwrap(),
        arguments
    );
    assert_eq!(events[events.len() - 2]["delta"]["stop_reason"], "tool_use");
}

#[test]
fn anthropic_answers_without_a_stream() {
    let mut request = anthropic_request();
    request["stream"] = json!(false);
    let answer = Answer::new()
        .think("Hm.")
        .text("On ")
        .text("it.")
        .call("Write", json!({"a": 1}));

    assert_eq!(
        document(answer.usage(USAGE), ANTHROPIC, &request),
        json!({
            "id": "<id>", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
            "content": [
                {"type": "thinking", "thinking": "Hm.", "signature": "bW9jaw=="},
                {"type": "text", "text": "On it."},
                {"type": "tool_use", "id": "<id>", "name": "Write", "input": {"a": 1}},
            ],
            "stop_reason": "tool_use", "stop_sequence": null,
            "usage": {"input_tokens": 200, "cache_creation_input_tokens": 0,
                      "cache_read_input_tokens": 1000, "output_tokens": 300},
        })
    );
}

#[test]
fn anthropic_requests_are_recorded_in_the_common_form() {
    let request = recorded(
        ANTHROPIC,
        &json!({
            "model": "claude-opus-5-6", "stream": true, "max_tokens": 128000,
            "thinking": {"type": "adaptive"}, "output_config": {"effort": "medium"},
            "system": [{"type": "text", "text": "Be brief."}],
            "tools": [{"name": "Write"}, {"name": "mcp__mia__send"}],
            "messages": [
                {"role": "user", "content": [
                    {"type": "text", "text": "<system-reminder>"}, {"type": "text", "text": "Write it."}]},
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "Hm.", "signature": "bW9jaw=="},
                    {"type": "text", "text": "On it."},
                    {"type": "tool_use", "id": "toolu_1", "name": "Write", "input": {"file_path": "a"}}]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_1", "content": "File created"},
                    {"type": "tool_result", "tool_use_id": "toolu_2",
                     "content": [{"type": "text", "text": "Not found"}]}]},
                {"role": "system", "content": "The date changed."},
            ],
        }),
    );

    assert_eq!(request.model, "claude-opus-5-6");
    assert!(request.stream);
    assert_eq!(
        Value::Object(request.options),
        json!({"max_tokens": 128000, "thinking": {"type": "adaptive"}, "output_config": {"effort": "medium"}})
    );
    assert_eq!(request.tools, ["Write", "mcp__mia__send"]);
    assert_eq!(
        request.messages,
        [
            Message::System("Be brief.".into()),
            Message::User("<system-reminder>".into()),
            Message::User("Write it.".into()),
            Message::Assistant("On it.".into()),
            call("Write", json!({"file_path": "a"})),
            Message::Result("File created".into()),
            Message::Result("Not found".into()),
            Message::System("The date changed.".into()),
        ]
    );
    assert_eq!(request.http.method, "POST");
    assert_eq!(
        request.http.headers["content-type"],
        "application/x-www-form-urlencoded"
    );
    assert_eq!(request.http.body["messages"][0]["role"], "user");
}

const RESPONSES: &str = "/v1/responses";

/// What Codex sends for most models: the only tool that runs others is `exec`, which takes a script.
fn code_mode_request() -> Value {
    json!({
        "model": "gpt-6.1-sol", "stream": true, "store": false,
        "input": [
            {"type": "additional_tools", "role": "developer", "tools": [
                {"type": "namespace", "name": "functions", "tools": [
                    {"type": "custom", "name": "exec", "format": {"type": "grammar"}},
                    {"type": "function", "name": "wait", "strict": false}]},
                {"type": "namespace", "name": "clock", "tools": [
                    {"type": "function", "name": "sleep", "strict": false}]}]},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Say something."}]},
        ],
    })
}

/// What Codex sends for models that call every tool directly.
fn direct_request() -> Value {
    json!({
        "model": "gpt-5.5", "stream": true, "store": false,
        "tools": [
            {"type": "function", "name": "exec_command", "strict": false},
            {"type": "custom", "name": "apply_patch", "format": {"type": "grammar"}},
            {"type": "namespace", "name": "mcp__mia", "tools": [{"type": "function", "name": "send"}]},
            {"type": "web_search"},
        ],
        "input": [{"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Say something."}]}],
    })
}

#[test]
fn responses_streams_reasoning_and_text_as_recorded() {
    let answer = Answer::new()
        .think("Thinking about it.")
        .text("This ")
        .text("reply ")
        .usage(USAGE);
    let reasoning = json!({"type": "reasoning", "id": "<id>", "encrypted_content": "bW9jaw==",
        "summary": [{"type": "summary_text", "text": "Thinking about it."}]});
    let message = json!({"type": "message", "id": "<id>", "role": "assistant", "status": "completed",
        "content": [{"type": "output_text", "text": "This reply ", "annotations": []}]});

    assert_eq!(
        events(answer, RESPONSES, &code_mode_request()),
        [
            json!({"type": "response.created", "response": {
                "id": "<id>", "object": "response", "status": "in_progress", "model": "gpt-6.1-sol", "output": []}}),
            json!({"type": "response.output_item.added", "output_index": 0,
                   "item": {"type": "reasoning", "id": "<id>", "summary": []}}),
            json!({"type": "response.reasoning_summary_part.added", "item_id": "<id>", "output_index": 0,
                   "summary_index": 0, "part": {"type": "summary_text", "text": ""}}),
            json!({"type": "response.reasoning_summary_text.delta", "item_id": "<id>", "output_index": 0,
                   "summary_index": 0, "delta": "Thinking about it."}),
            json!({"type": "response.output_item.done", "output_index": 0, "item": reasoning}),
            json!({"type": "response.output_item.added", "output_index": 1, "item": {
                "type": "message", "id": "<id>", "role": "assistant", "status": "in_progress", "content": []}}),
            json!({"type": "response.content_part.added", "item_id": "<id>", "output_index": 1,
                   "content_index": 0, "part": {"type": "output_text", "text": "", "annotations": []}}),
            json!({"type": "response.output_text.delta", "item_id": "<id>", "output_index": 1,
                   "content_index": 0, "delta": "This "}),
            json!({"type": "response.output_text.delta", "item_id": "<id>", "output_index": 1,
                   "content_index": 0, "delta": "reply "}),
            json!({"type": "response.output_item.done", "output_index": 1, "item": message}),
            json!({"type": "response.completed", "response": {
                "id": "<id>", "object": "response", "status": "completed", "model": "gpt-6.1-sol",
                "output": [reasoning, message],
                "usage": {"input_tokens": 1200, "input_tokens_details": {"cached_tokens": 1000},
                          "output_tokens": 300, "output_tokens_details": {"reasoning_tokens": 90},
                          "total_tokens": 1500}}}),
        ]
    );
}

/// The call a Codex model makes when the test asks for this one.
fn codex_call(request: &Value, name: &str, arguments: Value) -> Value {
    let events = events(Answer::new().call(name, arguments), RESPONSES, request);
    assert_eq!(events[1]["item"], events[2]["item"]);
    assert_eq!(
        (&events[1]["type"], &events[2]["type"]),
        (
            &json!("response.output_item.added"),
            &json!("response.output_item.done")
        )
    );
    events[1]["item"].clone()
}

#[test]
fn responses_calls_a_tool_through_a_script_when_that_is_the_only_way() {
    let request = code_mode_request();

    assert_eq!(
        codex_call(&request, "exec_command", json!({"cmd": "touch a"})),
        json!({"type": "custom_tool_call", "id": "<id>", "call_id": "<id>", "status": "completed",
               "name": "exec", "input": "text(await tools.exec_command({\"cmd\":\"touch a\"}))"})
    );
    assert_eq!(
        codex_call(&request, "apply_patch", json!("*** Begin Patch\n"))["input"],
        "text(await tools.apply_patch(\"*** Begin Patch\\n\"))"
    );
    // These two are on offer as they are.
    assert_eq!(
        codex_call(&request, "wait", json!({"cell_id": "1"})),
        json!({"type": "function_call", "id": "<id>", "call_id": "<id>", "status": "completed",
               "name": "wait", "arguments": "{\"cell_id\":\"1\"}"})
    );
    assert_eq!(
        codex_call(&request, "exec", json!("text(1)"))["input"],
        "text(1)"
    );
}

#[test]
fn responses_calls_a_tool_directly_when_it_is_on_offer() {
    let request = direct_request();

    assert_eq!(
        codex_call(&request, "exec_command", json!({"cmd": "touch a"})),
        json!({"type": "function_call", "id": "<id>", "call_id": "<id>", "status": "completed",
               "name": "exec_command", "arguments": "{\"cmd\":\"touch a\"}"})
    );
    assert_eq!(
        codex_call(&request, "apply_patch", json!("*** Begin Patch\n")),
        json!({"type": "custom_tool_call", "id": "<id>", "call_id": "<id>", "status": "completed",
               "name": "apply_patch", "input": "*** Begin Patch\n"})
    );
    assert_eq!(
        codex_call(&request, "mcp__mia__send", json!({})),
        json!({"type": "function_call", "id": "<id>", "call_id": "<id>", "status": "completed",
               "namespace": "mcp__mia", "name": "send", "arguments": "{}"})
    );
}

#[test]
fn responses_answers_without_a_stream() {
    let mut request = direct_request();
    request["stream"] = json!(false);
    let document = document(Answer::new().text("On ").text("it."), RESPONSES, &request);
    assert_eq!(document["status"], "completed");
    assert_eq!(document["output"][0]["content"][0]["text"], "On it.");
    assert_eq!(document["usage"]["total_tokens"], 125);
}

#[test]
fn responses_requests_are_recorded_in_the_common_form() {
    let mut request = code_mode_request();
    request["instructions"] = json!("Be brief.");
    request["reasoning"] = json!({"effort": "low"});
    request["input"].as_array_mut().unwrap().extend([
        json!({"role": "developer", "content": "No emoji."}),
        json!({"type": "reasoning", "summary": [], "encrypted_content": "bW9jaw=="}),
        json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "On it."}]}),
        json!({"type": "custom_tool_call", "call_id": "call_1", "name": "exec", "input": "text(1)"}),
        json!({"type": "custom_tool_call_output", "call_id": "call_1", "output": [
            {"type": "input_text", "text": "Script completed\n"}, {"type": "input_text", "text": "1"}]}),
        json!({"type": "function_call", "call_id": "call_2", "namespace": "mcp__mia", "name": "send",
               "arguments": "{\"to\":\"reviewer\"}"}),
        json!({"type": "function_call_output", "call_id": "call_2", "output": "sent"}),
    ]);
    let request = recorded(RESPONSES, &request);

    assert_eq!(request.model, "gpt-6.1-sol");
    assert_eq!(
        Value::Object(request.options),
        json!({"store": false, "reasoning": {"effort": "low"}})
    );
    assert_eq!(request.tools, ["exec", "wait", "clock__sleep"]);
    assert_eq!(
        request.messages,
        [
            Message::System("Be brief.".into()),
            Message::User("Say something.".into()),
            Message::System("No emoji.".into()),
            Message::Assistant("On it.".into()),
            call("exec", json!("text(1)")),
            Message::Result("Script completed\n1".into()),
            call("mcp__mia__send", json!({"to": "reviewer"})),
            Message::Result("sent".into()),
        ]
    );
    assert_eq!(
        recorded(RESPONSES, &direct_request()).tools,
        [
            "exec_command",
            "apply_patch",
            "mcp__mia__send",
            "web_search"
        ]
    );
    let mut short = direct_request();
    short["input"] = json!("Say something.");
    assert_eq!(
        recorded(RESPONSES, &short).messages,
        [Message::User("Say something.".into())]
    );
}

const CHAT: &str = "/v1/chat/completions";

/// What Pi sends to an OpenAI-compatible provider.
fn chat_request() -> Value {
    json!({
        "model": "mock-model", "stream": true, "stream_options": {"include_usage": true},
        "messages": [{"role": "user", "content": [{"type": "text", "text": "Say something."}]}],
        "tools": [{"type": "function", "function": {"name": "write", "parameters": {"type": "object"}}}],
    })
}

/// A chunk of a chat completion with one choice.
fn chunk(delta: Value, finish_reason: Value) -> Value {
    json!({"id": "<id>", "object": "chat.completion.chunk", "created": 0, "model": "mock-model",
           "choices": [{"index": 0, "delta": delta, "finish_reason": finish_reason}]})
}

#[test]
fn chat_streams_reasoning_and_text_as_recorded() {
    let answer = || {
        Answer::new()
            .think("Thinking ")
            .text("Hello ")
            .text("there")
            .usage(USAGE)
    };
    let end = json!({"id": "<id>", "object": "chat.completion.chunk", "created": 0, "model": "mock-model",
        "choices": [], "usage": {
            "prompt_tokens": 1200, "completion_tokens": 300, "total_tokens": 1500,
            "prompt_tokens_details": {"cached_tokens": 1000},
            "completion_tokens_details": {"reasoning_tokens": 90}}});
    let mut expected = vec![
        chunk(json!({"reasoning_content": "Thinking "}), Value::Null),
        chunk(json!({"content": "Hello "}), Value::Null),
        chunk(json!({"content": "there"}), Value::Null),
        chunk(json!({}), json!("stop")),
        end,
        json!("[DONE]"),
    ];
    let mut request = chat_request();
    assert_eq!(events(answer(), CHAT, &request), expected);

    // Token counts come only to those who ask.
    request.as_object_mut().unwrap().remove("stream_options");
    expected.remove(4);
    assert_eq!(events(answer(), CHAT, &request), expected);
}

#[test]
fn chat_calls_tools_as_recorded() {
    let answer = Answer::new()
        .call("write", json!({"path": "a"}))
        .call("write", json!({"path": "b"}));
    let events = events(answer, CHAT, &chat_request());

    let start = |index| {
        json!({"tool_calls": [{"index": index, "id": "<id>", "type": "function",
                                               "function": {"name": "write", "arguments": ""}}]})
    };
    assert_eq!(events[0], chunk(start(0), Value::Null));
    assert_eq!(events[3], chunk(start(1), Value::Null));
    let arguments = |index: u64| {
        let calls = events
            .iter()
            .map(|event| &event["choices"][0]["delta"]["tool_calls"][0]);
        let parts = calls.filter(|call| call["index"] == index);
        parts
            .filter_map(|call| call["function"]["arguments"].as_str())
            .collect::<String>()
    };
    assert_eq!(
        [arguments(0), arguments(1)],
        ["{\"path\":\"a\"}", "{\"path\":\"b\"}"]
    );
    assert_eq!(events[6], chunk(json!({}), json!("tool_calls")));
}

#[test]
fn chat_answers_without_a_stream() {
    let mut request = chat_request();
    request["stream"] = json!(false);
    let answer = Answer::new()
        .think("Hm.")
        .text("On ")
        .text("it.")
        .call("write", json!({"path": "a"}));

    assert_eq!(
        document(answer.usage(USAGE), CHAT, &request),
        json!({
            "id": "<id>", "object": "chat.completion", "created": 0, "model": "mock-model",
            "choices": [{"index": 0, "finish_reason": "tool_calls", "message": {
                "role": "assistant", "reasoning_content": "Hm.", "content": "On it.",
                "tool_calls": [{"id": "<id>", "type": "function",
                                "function": {"name": "write", "arguments": "{\"path\":\"a\"}"}}]}}],
            "usage": {
                "prompt_tokens": 1200, "completion_tokens": 300, "total_tokens": 1500,
                "prompt_tokens_details": {"cached_tokens": 1000},
                "completion_tokens_details": {"reasoning_tokens": 90}},
        })
    );
}

#[test]
fn chat_requests_are_recorded_in_the_common_form() {
    let mut request = chat_request();
    request["reasoning_effort"] = json!("medium");
    request["messages"] = json!([
        {"role": "system", "content": "Be brief."},
        {"role": "user", "content": [{"type": "text", "text": "Write it."}]},
        {"role": "assistant", "content": "On it.", "tool_calls": [
            {"id": "call_1", "type": "function", "function": {"name": "write", "arguments": "{\"path\":\"a\"}"}}]},
        {"role": "tool", "tool_call_id": "call_1", "content": "Written"},
    ]);
    let request = recorded(CHAT, &request);

    assert_eq!(request.model, "mock-model");
    assert!(request.stream);
    assert_eq!(
        Value::Object(request.options),
        json!({"stream_options": {"include_usage": true}, "reasoning_effort": "medium"})
    );
    assert_eq!(request.tools, ["write"]);
    assert_eq!(
        request.messages,
        [
            Message::System("Be brief.".into()),
            Message::User("Write it.".into()),
            Message::Assistant("On it.".into()),
            call("write", json!({"path": "a"})),
            Message::Result("Written".into()),
        ]
    );
}

const GEMINI: &str = "/v1beta/models/gemini-4-neon:streamGenerateContent?alt=sse";

/// What agy sends.
fn gemini_request() -> Value {
    json!({
        "contents": [{"role": "user", "parts": [{"text": "Say something."}]}],
        "generationConfig": {"thinkingConfig": {"includeThoughts": true, "thinkingLevel": "HIGH"}},
        "tools": [{"functionDeclarations": [{"name": "write_file"}, {"name": "run_command"}]}],
    })
}

/// A chunk with this one candidate and the default token counts.
fn candidate(candidate: Value) -> Value {
    json!({"candidates": [candidate], "modelVersion": "gemini-4-neon", "responseId": "<id>",
           "usageMetadata": {"promptTokenCount": 100, "cachedContentTokenCount": 0, "candidatesTokenCount": 20,
                             "thoughtsTokenCount": 5, "totalTokenCount": 125}})
}

#[test]
fn gemini_streams_reasoning_and_text_as_recorded() {
    let answer = Answer::new()
        .think("Thinking ")
        .text("Hello ")
        .text("there");
    let part =
        |part: Value| candidate(json!({"index": 0, "content": {"role": "model", "parts": [part]}}));
    assert_eq!(
        events(answer, GEMINI, &gemini_request()),
        [
            part(json!({"text": "Thinking ", "thought": true})),
            part(json!({"text": "Hello "})),
            part(json!({"text": "there"})),
            candidate(
                json!({"index": 0, "content": {"role": "model", "parts": [{"text": ""}]}, "finishReason": "STOP"})
            ),
        ]
    );
}

#[test]
fn gemini_calls_a_tool_as_recorded() {
    let answer = Answer::new().call("write_file", json!({"Path": "a"}));
    assert_eq!(
        events(answer, GEMINI, &gemini_request())[0]["candidates"][0]["content"]["parts"],
        json!([{"functionCall": {"name": "write_file", "args": {"Path": "a"}}, "thoughtSignature": "bW9jaw=="}])
    );
}

#[test]
fn gemini_answers_without_a_stream() {
    let path = "/v1beta/models/gemini-4-neon:generateContent";
    let answer = Answer::new().think("Hm.").text("On ").text("it.");
    assert_eq!(
        document(answer, path, &gemini_request()),
        candidate(
            json!({"index": 0, "finishReason": "STOP", "content": {"role": "model", "parts": [
            {"text": "Hm.", "thought": true}, {"text": "On it."}]}})
        )
    );
}

#[test]
fn gemini_requests_are_recorded_in_the_common_form() {
    let mut request = gemini_request();
    request["systemInstruction"] = json!({"role": "user", "parts": [{"text": "Be brief."}]});
    request["contents"].as_array_mut().unwrap().extend([
        json!({"role": "model", "parts": [
            {"text": "Hm.", "thought": true}, {"text": "On it."},
            {"functionCall": {"name": "write_file", "args": {"Path": "a"}}, "thoughtSignature": "bW9jaw=="}]}),
        json!({"role": "user", "parts": [
            {"functionResponse": {"name": "write_file", "response": {"output": "Written"}}}]}),
    ]);
    let request = recorded(GEMINI, &request);

    assert_eq!(request.model, "gemini-4-neon");
    assert!(request.stream);
    assert_eq!(
        request.options["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "HIGH"
    );
    assert_eq!(request.options.len(), 1);
    assert_eq!(request.tools, ["write_file", "run_command"]);
    assert_eq!(
        request.messages,
        [
            Message::System("Be brief.".into()),
            Message::User("Say something.".into()),
            Message::Assistant("On it.".into()),
            call("write_file", json!({"Path": "a"})),
            Message::Result("{\"output\":\"Written\"}".into()),
        ]
    );
}

#[test]
fn errors_are_worded_as_each_provider_words_them() {
    let limited = || Failure::new(429, "Slow down");
    let broken = || Failure::new(500, "Broken");

    assert_eq!(
        error(broken(), ANTHROPIC, &anthropic_request()),
        json!({"type": "error", "error": {"type": "api_error", "message": "Broken"}})
    );
    for (path, request) in [(RESPONSES, direct_request()), (CHAT, chat_request())] {
        assert_eq!(
            error(limited(), path, &request),
            json!({"error": {"message": "Slow down", "type": "rate_limit_error",
                             "code": "rate_limit_exceeded", "param": null}})
        );
        assert_eq!(
            error(broken(), path, &request),
            json!({"error": {"message": "Broken", "type": "server_error", "code": "server_error", "param": null}})
        );
    }
    assert_eq!(
        error(limited(), GEMINI, &gemini_request()),
        json!({"error": {"code": 429, "message": "Slow down", "status": "RESOURCE_EXHAUSTED"}})
    );
    assert_eq!(
        error(broken(), GEMINI, &gemini_request()),
        json!({"error": {"code": 500, "message": "Broken", "status": "INTERNAL"}})
    );

    for (path, request, field) in [
        (ANTHROPIC, anthropic_request(), "type"),
        (RESPONSES, direct_request(), "type"),
        (CHAT, chat_request(), "type"),
        (GEMINI, gemini_request(), "status"),
    ] {
        let special = error(limited().kind("usage_limit_reached"), path, &request);
        assert_eq!(special["error"][field], "usage_limit_reached");
    }
}

#[test]
fn pictures_are_found_in_every_protocol() {
    let url = "data:image/png;base64,Y2F0";
    let requests = [
        (
            ANTHROPIC,
            anthropic_request(),
            "messages",
            json!([{"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "Y2F0"}},
                {"type": "text", "text": "What is this?"},
            ]}]),
        ),
        (
            RESPONSES,
            direct_request(),
            "input",
            json!([{"type": "message", "role": "user", "content": [
                {"type": "input_image", "image_url": url},
                {"type": "input_text", "text": "What is this?"},
            ]}]),
        ),
        (
            CHAT,
            chat_request(),
            "messages",
            json!([{"role": "user", "content": [
                {"type": "image_url", "image_url": {"url": url}},
                {"type": "text", "text": "What is this?"},
            ]}]),
        ),
        (
            GEMINI,
            gemini_request(),
            "contents",
            json!([{"role": "user", "parts": [
                {"inlineData": {"mimeType": "image/png", "data": "Y2F0"}},
                {"text": "What is this?"},
            ]}]),
        ),
    ];
    for (path, mut request, conversation, messages) in requests {
        request[conversation] = messages;
        assert_eq!(recorded(path, &request).pictures(), [b"cat"], "{path}");
    }
}
