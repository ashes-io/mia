//! Gemini.

use serde_json::{Value, json};

use super::{Encoder, OPAQUE, Protocol, append, event, id, items, options, page, parameter, texts};
use crate::{
    HttpRequest, Message, Model, Request,
    reply::{Failure, Piece, Usage},
};

pub(super) struct Gemini;

impl Protocol for Gemini {
    fn read(&self, http: HttpRequest) -> Request {
        let body = &http.body;
        let mut messages: Vec<_> = texts(&body["systemInstruction"]["parts"])
            .into_iter()
            .map(Message::System)
            .collect();
        for content in items(&body["contents"]) {
            let say = if content["role"] == "model" {
                Message::Assistant
            } else {
                Message::User
            };
            for part in items(&content["parts"]) {
                let (call, response) = (&part["functionCall"], &part["functionResponse"]);
                if call.is_object() {
                    messages.push(Message::Call {
                        name: call["name"].as_str().unwrap_or_default().into(),
                        arguments: call["args"].clone(),
                    });
                } else if response.is_object() {
                    messages.push(Message::Result(response["response"].to_string()));
                } else if part["thought"] != true {
                    messages.extend(part["text"].as_str().map(|text| say(text.into())));
                }
            }
        }
        let declared = items(&body["tools"])
            .iter()
            .flat_map(|tool| items(&tool["functionDeclarations"]));
        let address = http.path.rsplit('/').next().unwrap_or_default();
        Request {
            model: address.split(':').next().unwrap_or_default().into(),
            stream: address.contains(":streamGenerateContent"),
            options: options(body, &["systemInstruction", "contents", "tools"]),
            messages,
            tools: declared
                .filter_map(|tool| Some(tool["name"].as_str()?.to_owned()))
                .collect(),
            http,
        }
    }

    fn answer(&self, request: &Request, usage: Usage) -> Box<dyn Encoder> {
        Box::new(Answer {
            id: id("resp"),
            model: request.model.clone(),
            usage,
            parts: Vec::new(),
        })
    }

    fn error(&self, failure: &Failure) -> Value {
        let status = match failure.status {
            400 => "INVALID_ARGUMENT",
            401 => "UNAUTHENTICATED",
            403 => "PERMISSION_DENIED",
            404 => "NOT_FOUND",
            429 => "RESOURCE_EXHAUSTED",
            500 => "INTERNAL",
            503 => "UNAVAILABLE",
            _ => "UNKNOWN",
        };
        let status = failure.kind.as_deref().unwrap_or(status);
        json!({"error": {"code": failure.status, "message": failure.message, "status": status}})
    }

    fn list(&self, models: &[Model], query: &str) -> Value {
        // Real tokens have to be escaped in a query too.
        let token = parameter(query, "pageToken").and_then(|token| token.strip_suffix("%3D"));
        let start = token.and_then(|token| token.parse().ok());
        let start = start.unwrap_or(0);
        let (page, more) = page(models, start, parameter(query, "pageSize"), 50);
        let mut list = json!({"models": page.iter().map(entry).collect::<Vec<_>>()});
        if more {
            list["nextPageToken"] = json!(format!("{}=", start + page.len()));
        }
        list
    }
}

fn entry(model: &Model) -> Value {
    let mut entry = json!({"name": format!("models/{}", model.id),
                           "supportedGenerationMethods": ["generateContent"]});
    if let Some(name) = &model.name {
        entry["displayName"] = json!(name);
    }
    if let Some(tokens) = model.context {
        entry["inputTokenLimit"] = json!(tokens);
    }
    if let Some(tokens) = model.output {
        entry["outputTokenLimit"] = json!(tokens);
    }
    if let Some(reasons) = model.reasons() {
        entry["thinking"] = json!(reasons);
    }
    entry
}

struct Answer {
    id: String,
    model: String,
    usage: Usage,
    parts: Vec<Value>,
}

impl Answer {
    fn response(&self, parts: &[Value], finish_reason: Option<&str>) -> Value {
        let usage = self.usage;
        let mut candidate = json!({"index": 0, "content": {"role": "model", "parts": parts}});
        if let Some(reason) = finish_reason {
            candidate["finishReason"] = json!(reason);
        }
        json!({
            "candidates": [candidate], "modelVersion": self.model, "responseId": self.id,
            "usageMetadata": {"promptTokenCount": usage.read(), "cachedContentTokenCount": usage.cached,
                              "candidatesTokenCount": usage.output, "thoughtsTokenCount": usage.reasoning,
                              "totalTokenCount": usage.total()},
        })
    }
}

impl Encoder for Answer {
    fn open(&mut self) -> String {
        String::new()
    }

    fn piece(&mut self, piece: &Piece) -> String {
        let part = match piece {
            Piece::Think(text) => json!({"text": text, "thought": true}),
            Piece::Text(text) => json!({"text": text}),
            Piece::Call { name, arguments } => {
                json!({"functionCall": {"name": name, "args": arguments}, "thoughtSignature": OPAQUE})
            }
        };
        let events = event(&self.response(std::slice::from_ref(&part), None));
        match (self.parts.last_mut(), part["text"].as_str()) {
            (Some(last), Some(text))
                if last["text"].is_string() && last["thought"] == part["thought"] =>
            {
                append(&mut last["text"], text);
            }
            _ => self.parts.push(part),
        }
        events
    }

    fn close(&mut self) -> String {
        event(&self.response(&[json!({"text": ""})], Some("STOP")))
    }

    fn whole(&mut self) -> Value {
        self.response(&self.parts, Some("STOP"))
    }
}
