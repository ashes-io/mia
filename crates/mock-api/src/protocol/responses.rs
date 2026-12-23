//! OpenAI Responses, with what Codex adds to it.

use serde_json::{Value, json};

use super::{
    Encoder, OPAQUE, Protocol, append, id, items, openai_error, openai_list, options, parsed,
    texts, typed_event,
};
use crate::{
    HttpRequest, Message, Model, Request,
    reply::{Failure, Piece, Usage},
};

pub(super) struct Responses;

impl Protocol for Responses {
    fn read(&self, http: HttpRequest) -> Request {
        let body = &http.body;
        let mut messages: Vec<_> = texts(&body["instructions"])
            .into_iter()
            .map(Message::System)
            .collect();
        if body["input"].is_string() {
            messages.extend(texts(&body["input"]).into_iter().map(Message::User));
        }
        for item in items(&body["input"]) {
            match item["type"].as_str() {
                None | Some("message") => {
                    let say = match item["role"].as_str() {
                        Some("assistant") => Message::Assistant,
                        Some("system" | "developer") => Message::System,
                        _ => Message::User,
                    };
                    messages.extend(texts(&item["content"]).into_iter().map(say));
                }
                Some("function_call") => messages.push(Message::Call {
                    name: full_name(item["namespace"].as_str(), item),
                    arguments: parsed(&item["arguments"]),
                }),
                Some("custom_tool_call") => messages.push(Message::Call {
                    name: full_name(item["namespace"].as_str(), item),
                    arguments: item["input"].clone(),
                }),
                Some("function_call_output" | "custom_tool_call_output") => {
                    messages.push(Message::Result(texts(&item["output"]).concat()));
                }
                _ => {}
            }
        }
        Request {
            model: body["model"].as_str().unwrap_or_default().into(),
            stream: body["stream"] == true,
            options: options(body, &["model", "stream", "instructions", "input", "tools"]),
            messages,
            tools: offers(body).into_iter().map(|offer| offer.name).collect(),
            http,
        }
    }

    fn answer(&self, request: &Request, usage: Usage) -> Box<dyn Encoder> {
        Box::new(Answer {
            id: id("resp"),
            model: request.model.clone(),
            usage,
            request: request.http.body.clone(),
            output: Vec::new(),
            growing: false,
        })
    }

    fn error(&self, failure: &Failure) -> Value {
        openai_error(failure)
    }

    fn list(&self, models: &[Model], _: &str) -> Value {
        openai_list(models)
    }
}

/// A tool the model may call.
struct Offer<'a> {
    /// The name the agent knows it by.
    name: String,
    namespace: Option<&'a str>,
    tool: &'a Value,
}

/// The tools on offer, which newer Codex models get as part of the input.
fn offers(body: &Value) -> Vec<Offer<'_>> {
    let added = items(&body["input"])
        .iter()
        .filter(|item| item["type"] == "additional_tools");
    let tools = items(&body["tools"])
        .iter()
        .chain(added.flat_map(|item| items(&item["tools"])));
    tools
        .flat_map(|tool| {
            let (namespace, tools) = if tool["type"] == "namespace" {
                // The names of ordinary tools leave this namespace out.
                let namespace = tool["name"].as_str().filter(|name| *name != "functions");
                (namespace, items(&tool["tools"]))
            } else {
                (None, std::slice::from_ref(tool))
            };
            tools.iter().map(move |tool| Offer {
                name: full_name(namespace, tool),
                namespace,
                tool,
            })
        })
        .collect()
}

fn full_name(namespace: Option<&str>, tool: &Value) -> String {
    // The provider's own tools, such as web search, have no name besides their type.
    let name = tool["name"]
        .as_str()
        .or(tool["type"].as_str())
        .unwrap_or_default();
    namespace.map_or(name.into(), |namespace| format!("{namespace}__{name}"))
}

/// Words a call so that the client runs the tool with this name.
///
/// Most Codex models work in "code mode": they are offered `exec`, which runs a script, and reach
/// all other tools from within that script.
fn call(request: &Value, name: &str, arguments: &Value) -> Value {
    let offers = offers(request);
    let find = |name: &str| offers.iter().find(|offer| offer.name == name);
    let custom = |name: &str, input: &str| {
        json!({"type": "custom_tool_call", "id": id("ctc"), "call_id": id("call"), "status": "completed",
               "name": name, "input": input})
    };
    let function = |name: &Value| {
        json!({"type": "function_call", "id": id("fc"), "call_id": id("call"), "status": "completed",
               "name": name, "arguments": arguments.to_string()})
    };
    match find(name) {
        Some(offer) if offer.tool["type"] == "custom" => {
            custom(name, arguments.as_str().unwrap_or_default())
        }
        Some(offer) => {
            let mut call = function(&offer.tool["name"]);
            if let Some(namespace) = offer.namespace {
                call["namespace"] = json!(namespace);
            }
            call
        }
        None if find("exec").is_some_and(|exec| exec.tool["type"] == "custom") => {
            custom("exec", &format!("text(await tools.{name}({arguments}))"))
        }
        None => function(&json!(name)),
    }
}

struct Answer {
    id: String,
    model: String,
    usage: Usage,
    /// The raw request, which says how tools are to be called.
    request: Value,
    output: Vec<Value>,
    /// Whether the last item is still open.
    growing: bool,
}

impl Answer {
    fn response(&self, status: &str) -> Value {
        json!({"id": self.id, "object": "response", "status": status, "model": self.model, "output": self.output})
    }

    fn start_item(&mut self, item: Value) -> String {
        let end = self.end_item();
        let index = self.output.len();
        self.output.push(item.clone());
        self.growing = true;
        end + &typed_event(
            json!({"type": "response.output_item.added", "output_index": index, "item": item}),
        )
    }

    fn end_item(&mut self) -> String {
        if !self.growing {
            return String::new();
        }
        self.growing = false;
        let index = self.output.len() - 1;
        let item = &mut self.output[index];
        if item["type"] == "reasoning" {
            item["encrypted_content"] = json!(OPAQUE);
        } else {
            item["status"] = json!("completed");
        }
        typed_event(
            json!({"type": "response.output_item.done", "output_index": index, "item": item}),
        )
    }

    /// Adds a chunk to the open item of this kind, or to a new one.
    fn grow(&mut self, kind: &Kind, text: &str) -> String {
        let mut events = String::new();
        let last = self.output.last().filter(|_| self.growing);
        if last.is_none_or(|item| item["type"] != kind.item["type"]) {
            let mut item = kind.item.clone();
            item["id"] = json!(id(kind.id));
            events += &self.start_item(item);
            events += &self.part_event(kind, kind.added, "part", &kind.part);
            self.output.last_mut().expect("just started")[kind.parts] = json!([kind.part]);
        }
        let item = self.output.last_mut().expect("an item is open");
        append(&mut item[kind.parts][0]["text"], text);
        events + &self.part_event(kind, kind.delta, "delta", &json!(text))
    }

    fn part_event(&self, kind: &Kind, name: &str, key: &str, value: &Value) -> String {
        let index = self.output.len() - 1;
        typed_event(
            json!({"type": name, "item_id": self.output[index]["id"], "output_index": index,
                           kind.index: 0, key: value}),
        )
    }
}

/// How an item that grows chunk by chunk is worded. It always has a single part.
struct Kind {
    id: &'static str,
    item: Value,
    /// The item's list of parts, and the field that says which of them an event is about.
    parts: &'static str,
    index: &'static str,
    part: Value,
    /// The events for a new part and for more text in it.
    added: &'static str,
    delta: &'static str,
}

impl Kind {
    fn reasoning() -> Self {
        Self {
            id: "rs",
            item: json!({"type": "reasoning", "summary": []}),
            parts: "summary",
            index: "summary_index",
            part: json!({"type": "summary_text", "text": ""}),
            added: "response.reasoning_summary_part.added",
            delta: "response.reasoning_summary_text.delta",
        }
    }

    fn message() -> Self {
        Self {
            id: "msg",
            item: json!({"type": "message", "role": "assistant", "status": "in_progress", "content": []}),
            parts: "content",
            index: "content_index",
            part: json!({"type": "output_text", "text": "", "annotations": []}),
            added: "response.content_part.added",
            delta: "response.output_text.delta",
        }
    }
}

impl Encoder for Answer {
    fn open(&mut self) -> String {
        typed_event(json!({"type": "response.created", "response": self.response("in_progress")}))
    }

    fn piece(&mut self, piece: &Piece) -> String {
        match piece {
            Piece::Think(text) => self.grow(&Kind::reasoning(), text),
            Piece::Text(text) => self.grow(&Kind::message(), text),
            Piece::Call { name, arguments } => {
                self.start_item(call(&self.request, name, arguments)) + &self.end_item()
            }
        }
    }

    fn close(&mut self) -> String {
        let end = self.end_item();
        end + &typed_event(json!({"type": "response.completed", "response": self.whole()}))
    }

    fn whole(&mut self) -> Value {
        self.end_item();
        let usage = self.usage;
        let mut response = self.response("completed");
        response["usage"] = json!({
            "input_tokens": usage.read(), "input_tokens_details": {"cached_tokens": usage.cached},
            "output_tokens": usage.written(), "output_tokens_details": {"reasoning_tokens": usage.reasoning},
            "total_tokens": usage.total(),
        });
        response
    }
}
