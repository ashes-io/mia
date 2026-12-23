//! OpenAI Chat Completions.

use serde_json::{Value, json};

use super::{
    Encoder, Protocol, event, halves, id, items, openai_error, openai_list, options, parsed, texts,
};
use crate::{
    HttpRequest, Message, Model, Request,
    reply::{Failure, Piece, Usage},
};

pub(super) struct ChatCompletions;

impl Protocol for ChatCompletions {
    fn read(&self, http: HttpRequest) -> Request {
        let body = &http.body;
        let mut messages = Vec::new();
        for message in items(&body["messages"]) {
            let say = match message["role"].as_str() {
                Some("assistant") => Message::Assistant,
                Some("system" | "developer") => Message::System,
                Some("tool") => Message::Result,
                _ => Message::User,
            };
            messages.extend(texts(&message["content"]).into_iter().map(say));
            messages.extend(
                items(&message["tool_calls"])
                    .iter()
                    .map(|call| Message::Call {
                        name: call["function"]["name"].as_str().unwrap_or_default().into(),
                        arguments: parsed(&call["function"]["arguments"]),
                    }),
            );
        }
        Request {
            model: body["model"].as_str().unwrap_or_default().into(),
            stream: body["stream"] == true,
            options: options(body, &["model", "stream", "messages", "tools"]),
            messages,
            tools: items(&body["tools"])
                .iter()
                .filter_map(|tool| Some(tool["function"]["name"].as_str()?.to_owned()))
                .collect(),
            http,
        }
    }

    fn answer(&self, request: &Request, usage: Usage) -> Box<dyn Encoder> {
        Box::new(Answer {
            id: id("chatcmpl"),
            model: request.model.clone(),
            usage,
            reports_usage: request.http.body["stream_options"]["include_usage"] == true,
            reasoning: String::new(),
            text: String::new(),
            calls: Vec::new(),
        })
    }

    fn error(&self, failure: &Failure) -> Value {
        openai_error(failure)
    }

    fn list(&self, models: &[Model], _: &str) -> Value {
        openai_list(models)
    }
}

struct Answer {
    id: String,
    model: String,
    usage: Usage,
    /// Whether the stream ends with the token counts.
    reports_usage: bool,
    reasoning: String,
    text: String,
    calls: Vec<Value>,
}

impl Answer {
    fn chunk(&self, choices: Value) -> Value {
        json!({"id": self.id, "object": "chat.completion.chunk", "created": 0, "model": self.model,
               "choices": choices})
    }

    fn delta(&self, delta: Value, finish_reason: Value) -> String {
        event(&self.chunk(json!([{"index": 0, "delta": delta, "finish_reason": finish_reason}])))
    }

    fn finish_reason(&self) -> Value {
        json!(if self.calls.is_empty() {
            "stop"
        } else {
            "tool_calls"
        })
    }

    fn usage(&self) -> Value {
        let usage = self.usage;
        json!({"prompt_tokens": usage.read(), "completion_tokens": usage.written(), "total_tokens": usage.total(),
               "prompt_tokens_details": {"cached_tokens": usage.cached},
               "completion_tokens_details": {"reasoning_tokens": usage.reasoning}})
    }
}

impl Encoder for Answer {
    fn open(&mut self) -> String {
        String::new()
    }

    fn piece(&mut self, piece: &Piece) -> String {
        match piece {
            Piece::Think(text) => {
                self.reasoning += text;
                self.delta(json!({"reasoning_content": text}), Value::Null)
            }
            Piece::Text(text) => {
                self.text += text;
                self.delta(json!({"content": text}), Value::Null)
            }
            Piece::Call { name, arguments } => {
                let index = self.calls.len();
                let arguments = arguments.to_string();
                let mut call = json!({"id": id("call"), "type": "function",
                                      "function": {"name": name, "arguments": arguments}});
                self.calls.push(call.clone());
                call["index"] = json!(index);
                call["function"]["arguments"] = json!("");
                let parts = halves(&arguments)
                    .map(|part| json!({"index": index, "function": {"arguments": part}}));
                let calls = std::iter::once(call).chain(parts);
                calls
                    .map(|call| self.delta(json!({"tool_calls": [call]}), Value::Null))
                    .collect()
            }
        }
    }

    fn close(&mut self) -> String {
        let mut events = self.delta(json!({}), self.finish_reason());
        if self.reports_usage {
            let mut chunk = self.chunk(json!([]));
            chunk["usage"] = self.usage();
            events += &event(&chunk);
        }
        events + "data: [DONE]\n\n"
    }

    fn whole(&mut self) -> Value {
        let mut message = json!({"role": "assistant", "content": self.text});
        if !self.reasoning.is_empty() {
            message["reasoning_content"] = json!(self.reasoning);
        }
        if !self.calls.is_empty() {
            message["tool_calls"] = json!(self.calls);
        }
        json!({"id": self.id, "object": "chat.completion", "created": 0, "model": self.model,
               "choices": [{"index": 0, "message": message, "finish_reason": self.finish_reason()}],
               "usage": self.usage()})
    }
}
