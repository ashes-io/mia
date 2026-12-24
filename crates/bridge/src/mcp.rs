//! The Model Context Protocol, as far as a server with nothing but tools needs it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mia_domain::Role;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Ask, Responder, ToolResult,
    bridge::Connection,
    request::Content,
    tools,
    wire::{Lines, Sender},
};

/// The newest comes first and is offered to clients that ask for a version not listed.
/// For tools the versions do not differ.
const VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;

/// A request, or a notification if it has no `id`.
#[derive(Deserialize)]
struct Incoming {
    method: String,
    id: Option<Value>,
    #[serde(default)]
    params: Value,
}

/// Serves one client until it leaves or its session ends.
pub fn serve(connection: &Connection, lines: &mut Lines) {
    let calls = OpenCalls::default();
    while let Some(line) = lines.next()
        && let Some(role) = connection.role()
    {
        if let Some(answer) = receive(connection, &calls, &line, role) {
            connection.sender.send(&answer);
        }
    }
}

/// Tells a client to ask for the list of tools again.
pub fn tools_changed() -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
}

/// Deals with one message. Returns the answer, unless there is none or the engine will give it.
fn receive(connection: &Connection, calls: &OpenCalls, line: &[u8], role: Role) -> Option<Value> {
    let message: Value = match serde_json::from_slice(line) {
        Ok(message) => message,
        Err(error) => return Some(failure(Value::Null, PARSE_ERROR, &error.to_string())),
    };
    let Ok(Incoming { method, id, params }) = Incoming::deserialize(message) else {
        return Some(failure(Value::Null, INVALID_REQUEST, "this is no request"));
    };
    let Some(id) = id else {
        match &*method {
            "notifications/initialized" => connection.listen(),
            "notifications/cancelled" => {
                calls.close(&params["requestId"]);
            }
            _ => {}
        }
        return None;
    };
    Some(match &*method {
        "initialize" => success(id, introduction(&params)),
        "ping" => success(id, json!({})),
        "tools/list" => {
            let tools = tools::definitions(tools::names(role));
            success(id, json!({"tools": tools}))
        }
        "tools/call" => return call(connection, calls, id, params, role),
        _ => failure(id, METHOD_NOT_FOUND, &format!("unknown method: {method}")),
    })
}

fn introduction(client: &Value) -> Value {
    let version = VERSIONS
        .into_iter()
        .find(|version| client["protocolVersion"] == *version)
        .unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": true}},
        "serverInfo": {"name": "mia", "version": env!("CARGO_PKG_VERSION")},
    })
}

fn call(
    connection: &Connection,
    calls: &OpenCalls,
    id: Value,
    mut params: Value,
    role: Role,
) -> Option<Value> {
    let names = tools::names(role);
    let name = params["name"].as_str().unwrap_or_default();
    let Some(name) = names.iter().find(|known| **known == name) else {
        let known = names.join(", ");
        let problem = format!("unknown tool: {name}. This session has these tools: {known}");
        return Some(failure(id, INVALID_PARAMS, &problem));
    };
    match tools::parse(name, params["arguments"].take()) {
        Ok(call) => {
            let responder = calls.open(id, connection.sender.clone());
            connection.ask(Ask::Call(call, responder));
            None
        }
        Err(advice) => Some(success(id, content(&ToolResult::error(advice)))),
    }
}

/// The ids of the calls that the engine has not answered yet.
#[derive(Clone, Default)]
struct OpenCalls(Arc<Mutex<Vec<Value>>>);

impl OpenCalls {
    fn open(&self, id: Value, sender: Arc<Sender>) -> Responder<ToolResult> {
        self.ids().push(id.clone());
        let calls = self.clone();
        Responder::new(move |result| {
            let result = result.unwrap_or_else(|| ToolResult::error("mia could not do this"));
            // A client does not expect an answer to a call it has canceled.
            calls.close(&id) && sender.send(&success(id, content(&result)))
        })
    }

    /// Whether the call was still open.
    fn close(&self, id: &Value) -> bool {
        let mut ids = self.ids();
        let position = ids.iter().position(|open| open == id);
        position.map(|position| ids.swap_remove(position)).is_some()
    }

    fn ids(&self) -> MutexGuard<'_, Vec<Value>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn failure(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn content(result: &ToolResult) -> Value {
    let content = match &result.content {
        Content::Text(text) => json!({"type": "text", "text": text}),
        Content::Picture(png) => json!({"type": "image", "data": png, "mimeType": "image/png"}),
    };
    json!({"content": [content], "isError": result.is_error})
}
