//! The Model Context Protocol, as far as a server with nothing but tools needs it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Responder, ToolResult,
    request::Content,
    wire::{Lines, Sender},
};

/// The newest comes first and is offered to clients that ask for a version not listed.
/// For tools the versions do not differ.
const VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;

/// What a client is served.
pub trait Server {
    /// What a client is told about the tools as a whole.
    fn instructions(&self) -> Option<&str> {
        None
    }

    /// The tools there are now, as MCP describes them. `None` once this is over.
    fn tools(&self) -> Option<Vec<&'static Value>>;

    /// Has one of these tools do its work. This must not block.
    fn call(&self, tool: &str, arguments: Value, answer: Responder<ToolResult>);

    /// The client wants to be told when the tools change.
    fn listen(&self) {}
}

/// A request, or a notification if it has no `id`.
#[derive(Deserialize)]
struct Incoming {
    method: String,
    id: Option<Value>,
    #[serde(default)]
    params: Value,
}

/// Serves one client until it leaves or the server is over.
pub fn serve(server: &impl Server, sender: &Arc<Sender>, lines: &mut Lines) {
    let client = Client {
        server,
        sender,
        calls: OpenCalls::default(),
    };
    while let Some(line) = lines.next()
        && let Some(tools) = server.tools()
    {
        if let Some(answer) = client.receive(&line, &tools) {
            sender.send(&answer);
        }
    }
}

/// Tells a client to ask for the list of tools again.
pub fn tools_changed() -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})
}

struct Client<'a, S> {
    server: &'a S,
    sender: &'a Arc<Sender>,
    calls: OpenCalls,
}

impl<S: Server> Client<'_, S> {
    /// Deals with one message. Returns the answer, unless there is none or the server will give
    /// it.
    fn receive(&self, line: &[u8], tools: &[&Value]) -> Option<Value> {
        let message: Value = match serde_json::from_slice(line) {
            Ok(message) => message,
            Err(error) => return Some(failure(Value::Null, PARSE_ERROR, &error.to_string())),
        };
        let Ok(Incoming { method, id, params }) = Incoming::deserialize(message) else {
            return Some(failure(Value::Null, INVALID_REQUEST, "this is no request"));
        };
        let Some(id) = id else {
            match &*method {
                "notifications/initialized" => self.server.listen(),
                "notifications/cancelled" => {
                    self.calls.close(&params["requestId"]);
                }
                _ => {}
            }
            return None;
        };
        Some(match &*method {
            "initialize" => success(id, introduction(&params, self.server.instructions())),
            "ping" => success(id, json!({})),
            "tools/list" => success(id, json!({"tools": tools})),
            "tools/call" => return self.call(id, params, tools),
            _ => failure(id, METHOD_NOT_FOUND, &format!("unknown method: {method}")),
        })
    }

    fn call(&self, id: Value, mut params: Value, tools: &[&Value]) -> Option<Value> {
        let names: Vec<_> = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        let name = params["name"].as_str().unwrap_or_default();
        let Some(name) = names.iter().find(|known| **known == name) else {
            let known = names.join(", ");
            let problem = format!("unknown tool: {name}. There are these tools: {known}");
            return Some(failure(id, INVALID_PARAMS, &problem));
        };
        let answer = self.calls.open(id, self.sender.clone());
        self.server.call(name, params["arguments"].take(), answer);
        None
    }
}

fn introduction(client: &Value, instructions: Option<&str>) -> Value {
    let version = VERSIONS
        .into_iter()
        .find(|version| client["protocolVersion"] == *version)
        .unwrap_or(VERSIONS[0]);
    let mut introduction = json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": true}},
        "serverInfo": {"name": "mia", "version": env!("CARGO_PKG_VERSION")},
    });
    if let Some(instructions) = instructions {
        introduction["instructions"] = instructions.into();
    }
    introduction
}

/// The ids of the calls that have no answer yet.
#[derive(Clone, Default)]
struct OpenCalls(Arc<Mutex<Vec<Value>>>);

impl OpenCalls {
    fn open(&self, id: Value, sender: Arc<Sender>) -> Responder<ToolResult> {
        self.ids().push(id.clone());
        let calls = self.clone();
        Responder::new(move |result| {
            let result = result.unwrap_or_else(|| ToolResult::error("Mia could not do this"));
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
