//! Anthropic Messages.

use serde_json::{Value, json};

use super::{
    Encoder, OPAQUE, Protocol, append, halves, id, items, options, page, parameter, texts,
    typed_event,
};
use crate::{
    HttpRequest, Message, Model, Request,
    reply::{Failure, Piece, Usage},
};

pub(super) struct Messages;

impl Protocol for Messages {
    fn read(&self, http: HttpRequest) -> Request {
        let body = &http.body;
        let mut messages: Vec<_> = texts(&body["system"])
            .into_iter()
            .map(Message::System)
            .collect();
        for message in items(&body["messages"]) {
            let say = match message["role"].as_str() {
                Some("assistant") => Message::Assistant,
                Some("system") => Message::System,
                _ => Message::User,
            };
            let content = &message["content"];
            if content.is_string() {
                messages.extend(texts(content).into_iter().map(say));
                continue;
            }
            for block in items(content) {
                match block["type"].as_str() {
                    Some("text") => {
                        messages.extend(block["text"].as_str().map(|text| say(text.into())))
                    }
                    Some("tool_use") => messages.push(Message::Call {
                        name: block["name"].as_str().unwrap_or_default().into(),
                        arguments: block["input"].clone(),
                    }),
                    Some("tool_result") => {
                        messages.push(Message::Result(texts(&block["content"]).concat()));
                    }
                    _ => {}
                }
            }
        }
        Request {
            model: body["model"].as_str().unwrap_or_default().into(),
            stream: body["stream"] == true,
            options: options(body, &["model", "stream", "system", "messages", "tools"]),
            messages,
            tools: items(&body["tools"])
                .iter()
                .filter_map(|tool| Some(tool["name"].as_str()?.to_owned()))
                .collect(),
            http,
        }
    }

    fn answer(&self, request: &Request, usage: Usage) -> Box<dyn Encoder> {
        Box::new(Answer {
            id: id("msg"),
            model: request.model.clone(),
            usage,
            content: Vec::new(),
        })
    }

    fn error(&self, failure: &Failure) -> Value {
        let kind = match failure.status {
            401 => "authentication_error",
            403 => "permission_error",
            404 => "not_found_error",
            429 => "rate_limit_error",
            529 => "overloaded_error",
            400..500 => "invalid_request_error",
            _ => "api_error",
        };
        let kind = failure.kind.as_deref().unwrap_or(kind);
        json!({"type": "error", "error": {"type": kind, "message": failure.message}})
    }

    fn list(&self, models: &[Model], query: &str) -> Value {
        let after = parameter(query, "after_id");
        let start = after.and_then(|id| models.iter().position(|model| model.id == id));
        let start = start.map_or(0, |last| last + 1);
        let (page, more) = page(models, start, parameter(query, "limit"), 20);
        json!({
            "data": page.iter().map(entry).collect::<Vec<_>>(), "has_more": more,
            "first_id": page.first().map(|model| &model.id), "last_id": page.last().map(|model| &model.id),
        })
    }
}

fn entry(model: &Model) -> Value {
    let support = |supported: bool| json!({"supported": supported});
    let mut capabilities = json!({});
    if let Some(images) = model.images {
        capabilities["image_input"] = support(images);
    }
    if let (Some(reasons), Some(levels)) = (model.reasons(), &model.efforts) {
        capabilities["thinking"] = support(reasons);
        capabilities["effort"] = support(reasons);
        for level in ["low", "medium", "high", "xhigh", "max"] {
            capabilities["effort"][level] = support(levels.iter().any(|known| known == level));
        }
    }
    let known = capabilities.as_object().is_some_and(|map| !map.is_empty());
    json!({
        "type": "model", "id": model.id, "display_name": model.name.as_ref().unwrap_or(&model.id),
        "created_at": "1970-01-01T00:00:00Z", "max_input_tokens": model.context, "max_tokens": model.output,
        "capabilities": known.then_some(capabilities),
    })
}

struct Answer {
    id: String,
    model: String,
    usage: Usage,
    /// The blocks sent so far; the last one may still grow.
    content: Vec<Value>,
}

impl Answer {
    fn message(&self, content: &[Value], stop_reason: Value, output_tokens: u64) -> Value {
        json!({
            "id": self.id, "type": "message", "role": "assistant", "model": self.model,
            "content": content, "stop_reason": stop_reason, "stop_sequence": null,
            "usage": {"input_tokens": self.usage.input, "cache_creation_input_tokens": 0,
                      "cache_read_input_tokens": self.usage.cached, "output_tokens": output_tokens},
        })
    }

    fn stop_reason(&self) -> Value {
        let calls = self.content.iter().any(|block| block["type"] == "tool_use");
        json!(if calls { "tool_use" } else { "end_turn" })
    }

    fn is_in(&self, kind: &str) -> bool {
        self.content
            .last()
            .is_some_and(|block| block["type"] == kind)
    }

    fn start_block(&mut self, block: Value) -> String {
        let end = self.end_block();
        let event = json!({"type": "content_block_start", "index": self.content.len(), "content_block": block});
        self.content.push(block);
        end + &typed_event(event)
    }

    fn delta(&self, delta: Value) -> String {
        let index = self.content.len() - 1;
        typed_event(json!({"type": "content_block_delta", "index": index, "delta": delta}))
    }

    fn end_block(&mut self) -> String {
        let mut events = String::new();
        if self.is_in("thinking") {
            self.content.last_mut().expect("a block is open")["signature"] = json!(OPAQUE);
            events += &self.delta(json!({"type": "signature_delta", "signature": OPAQUE}));
        }
        if let Some(index) = self.content.len().checked_sub(1) {
            events += &typed_event(json!({"type": "content_block_stop", "index": index}));
        }
        events
    }

    /// Adds a chunk to the open block of this kind, or to a new one.
    fn grow(&mut self, kind: &str, block: Value, delta: Value, text: &str) -> String {
        let start = if self.is_in(kind) {
            String::new()
        } else {
            self.start_block(block)
        };
        append(
            &mut self.content.last_mut().expect("a block is open")[kind],
            text,
        );
        start + &self.delta(delta)
    }
}

impl Encoder for Answer {
    fn open(&mut self) -> String {
        typed_event(json!({"type": "message_start", "message": self.message(&[], Value::Null, 1)}))
    }

    fn piece(&mut self, piece: &Piece) -> String {
        match piece {
            Piece::Think(text) => self.grow(
                "thinking",
                json!({"type": "thinking", "thinking": "", "signature": ""}),
                json!({"type": "thinking_delta", "thinking": text}),
                text,
            ),
            Piece::Text(text) => self.grow(
                "text",
                json!({"type": "text", "text": ""}),
                json!({"type": "text_delta", "text": text}),
                text,
            ),
            Piece::Call { name, arguments } => {
                let block =
                    json!({"type": "tool_use", "id": id("toolu"), "name": name, "input": {}});
                let start = self.start_block(block);
                self.content.last_mut().expect("the call is open")["input"] = arguments.clone();
                let deltas = halves(&arguments.to_string()).map(|part| {
                    self.delta(json!({"type": "input_json_delta", "partial_json": part}))
                });
                start + &deltas.concat()
            }
        }
    }

    fn close(&mut self) -> String {
        let delta = json!({"stop_reason": self.stop_reason(), "stop_sequence": null});
        let usage = json!({"output_tokens": self.usage.written()});
        self.end_block()
            + &typed_event(json!({"type": "message_delta", "delta": delta, "usage": usage}))
            + &typed_event(json!({"type": "message_stop"}))
    }

    fn whole(&mut self) -> Value {
        self.end_block();
        self.message(&self.content, self.stop_reason(), self.usage.written())
    }
}
