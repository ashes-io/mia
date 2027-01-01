//! What OpenCode's loopback HTTP endpoints and Server-Sent Events say, as far as Mia uses them.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use mia_domain::ToolEnd;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PluginList {
    pub data: Vec<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct ModelList {
    pub data: Vec<Value>,
}

pub struct RawModel {
    pub provider_id: String,
    pub provider_name: String,
    pub id: String,
    pub name: String,
    pub context: Option<u64>,
    pub output: Option<u64>,
    pub variants: Vec<String>,
    pub default_variant: Option<String>,
}

impl RawModel {
    pub fn from_json(value: &Value) -> Option<Self> {
        let provider_id = value["providerID"].as_str()?.to_owned();
        let id = value["id"].as_str()?.to_owned();
        let name = value["name"].as_str().unwrap_or(&id).to_owned();
        let provider_name = value["providerName"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let variants = match &value["variants"] {
            Value::Array(items) => items
                .iter()
                .filter_map(|it| it.as_str().or_else(|| it["id"].as_str()).map(str::to_owned))
                .collect(),
            Value::Object(map) => map.keys().cloned().collect(),
            _ => Vec::new(),
        };
        let default_variant = value["experimental"]["defaultVariant"]
            .as_str()
            .map(str::to_owned);
        Some(Self {
            provider_id,
            provider_name,
            id,
            name,
            context: value["limit"]["context"].as_u64(),
            output: value["limit"]["output"].as_u64(),
            variants,
            default_variant,
        })
    }
}

#[derive(Default)]
pub struct ConfigData {
    pub model: ConfiguredModel,
    pub mcp_servers: Vec<String>,
}

#[derive(Default)]
pub struct ConfiguredModel {
    pub provider_id: Option<String>,
    pub model: Option<String>,
    pub variant: Option<String>,
}

impl ConfigData {
    pub fn from_json(raw: &Value) -> Self {
        let mut out = Self::default();
        let root = raw.get("data").unwrap_or(raw);
        match root {
            Value::Array(items) => {
                for item in items {
                    let doc = if item["info"].is_object() {
                        &item["info"]
                    } else {
                        item
                    };
                    out.merge_layer(doc);
                }
            }
            Value::Object(_) => out.merge_layer(root),
            _ => {}
        }
        out
    }

    fn merge_layer(&mut self, doc: &Value) {
        fn non_empty(value: &Value) -> Option<&str> {
            value.as_str().map(str::trim).filter(|s| !s.is_empty())
        }
        if !doc.is_object() {
            return;
        }
        match &doc["model"] {
            Value::Object(_) => {
                let model = &doc["model"];
                if let (Some(provider), Some(id)) = (
                    non_empty(&model["providerID"]),
                    non_empty(&model["model"]).or_else(|| non_empty(&model["id"])),
                ) {
                    self.model.set_id(provider, id);
                }
                if let Some(variant) = non_empty(&model["variant"]) {
                    self.model.variant = Some(variant.to_owned());
                }
            }
            Value::String(text) => {
                if let Some((provider, id)) = text.trim().split_once('/')
                    && !provider.is_empty()
                    && !id.is_empty()
                {
                    self.model.set_id(provider, id);
                }
            }
            _ => {}
        }
        let servers = doc["mcp"]["servers"]
            .as_object()
            .or_else(|| doc["mcp"].as_object());
        if let Some(servers) = servers {
            for (name, entry) in servers {
                if entry.is_object() && !self.mcp_servers.contains(name) {
                    self.mcp_servers.push(name.clone());
                }
            }
        }
    }
}

impl ConfiguredModel {
    fn set_id(&mut self, provider: &str, id: &str) {
        if self.provider_id.as_deref() != Some(provider) || self.model.as_deref() != Some(id) {
            self.variant = None;
        }
        self.provider_id = Some(provider.to_owned());
        self.model = Some(id.to_owned());
    }

    pub fn full_id(&self) -> Option<String> {
        let provider = self.provider_id.as_deref()?.trim();
        let model = self.model.as_deref()?.trim();
        (!provider.is_empty() && !model.is_empty()).then(|| format!("{provider}/{model}"))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct DefaultModelEnvelope {
    pub data: DefaultModelData,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct DefaultModelData {
    #[serde(rename = "providerID")]
    pub provider_id: Option<String>,
    #[serde(rename = "modelID")]
    pub model_id: Option<String>,
}

impl DefaultModelData {
    pub fn full_id(&self) -> Option<String> {
        Some(format!(
            "{}/{}",
            self.provider_id.as_deref()?,
            self.model_id.as_deref()?
        ))
    }
}

pub fn session_id(reply: &Value) -> Option<String> {
    reply["data"]["id"]
        .as_str()
        .or_else(|| reply["id"].as_str())
        .map(str::to_owned)
}

pub fn inbox_id(reply: &Value) -> Option<String> {
    reply["data"]["id"]
        .as_str()
        .or_else(|| reply["data"]["inboxID"].as_str())
        .map(str::to_owned)
}

/// What a user can name.
#[derive(Clone, Deserialize)]
pub struct Offered {
    /// A command has none.
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Only an agent has one.
    pub mode: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

impl Offered {
    /// What stands after the prefix.
    pub fn called(&self) -> &str {
        self.id.as_deref().unwrap_or(&self.name)
    }

    pub fn is_agent(&self) -> bool {
        self.mode.is_some()
    }

    /// Whether the user can name it. The agent they speak to is chosen elsewhere.
    pub fn is_for_the_user(&self) -> bool {
        !self.hidden && self.mode.as_deref() != Some("primary")
    }
}

/// How OpenCode is told of a file or a folder.
pub fn attachment(path: &Path) -> Value {
    const IN_A_PATH: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'/')
        .remove(b'.')
        .remove(b'-')
        .remove(b'_');
    let name = path.file_name().unwrap_or(path.as_os_str());
    let place = path.to_string_lossy();
    json!({
        "uri": format!("file://{}", utf8_percent_encode(&place, IN_A_PATH)),
        "name": name.to_string_lossy(),
    })
}

/// One event from OpenCode's `/api/event` stream.
#[derive(Debug)]
pub enum Event {
    SessionChanged {
        session_id: Option<String>,
        has_parent: bool,
    },
    SessionShown {
        session_id: String,
    },
    InboxEnqueued {
        session_id: String,
        inbox_id: Option<String>,
        background_shell: Option<String>,
    },
    InboxDelivered {
        session_id: String,
        inbox_id: Option<String>,
    },
    ExecutionStarted {
        session_id: String,
    },
    StepStarted {
        session_id: String,
        model: Option<String>,
    },
    StepFirstToken {
        session_id: String,
    },
    TextDelta {
        session_id: String,
        delta: String,
    },
    ReasoningDelta {
        session_id: String,
        delta: String,
    },
    ToolInputStarted {
        session_id: String,
        id: String,
        name: String,
    },
    ToolCalled {
        session_id: String,
        id: String,
        tool: Option<String>,
        input: Value,
    },
    ToolProgress {
        session_id: String,
        id: String,
        shell_id: Option<String>,
        delta: Option<String>,
        output: Option<String>,
    },
    ShellCreated {
        shell_id: String,
        session_id: String,
        call_id: String,
        file: Option<PathBuf>,
    },
    ShellOutput {
        shell_id: String,
        delta: String,
    },
    ShellExited {
        shell_id: String,
        succeeded: bool,
    },
    /// The shell runs what the user has written for it.
    UsersShellStarted {
        session_id: String,
        shell_id: String,
    },
    UsersShellEnded {
        shell_id: String,
        end: ToolEnd,
        output: String,
    },
    ToolSuccess {
        session_id: String,
        id: String,
        content: Value,
        metadata: Value,
    },
    ToolFailed {
        session_id: String,
        id: String,
        reason: String,
        permission_error: bool,
    },
    PermissionAsked(PermissionRequest),
    PermissionReplied {
        req_id: String,
        rejected: bool,
    },
    FormCreated(FormRequest),
    FormClosed {
        form_id: String,
    },
    StepEnded {
        session_id: String,
        input: u64,
        cached: u64,
        output: u64,
        total: u64,
    },
    RetryScheduled {
        session_id: String,
        reason: String,
    },
    Compacted {
        session_id: String,
    },
    NotCompacted {
        session_id: String,
        /// The user has asked for it, and the turn is about nothing else.
        is_wanted: bool,
        reason: String,
    },
    ExecutionSucceeded {
        session_id: String,
    },
    ExecutionInterrupted {
        session_id: String,
    },
    ExecutionFailed {
        session_id: String,
        reason: String,
    },
    /// Of the commands or of the skills.
    CommandsChanged,
    Other,
}

#[derive(Debug)]
pub struct PermissionRequest {
    pub session_id: String,
    pub req_id: String,
    pub call_id: String,
    pub action: String,
    pub resources: Vec<String>,
    pub save: Vec<String>,
}

#[derive(Debug)]
pub struct FormRequest {
    pub session_id: String,
    pub form_id: String,
    pub fields: Vec<WireFormField>,
}

#[derive(Debug)]
pub struct WireFormField {
    pub key: String,
    pub multiselect: bool,
    pub question: String,
    pub options: Vec<WireFormOption>,
}

#[derive(Debug)]
pub struct WireFormOption {
    pub text: String,
    pub detail: Option<String>,
}

impl<'de> Deserialize<'de> for Event {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(deserializer)?;
        Ok(parse_event(&raw).unwrap_or(Self::Other))
    }
}

fn parse_event(raw: &Value) -> Option<Event> {
    let envelope = if raw["payload"].is_object() {
        &raw["payload"]
    } else {
        raw
    };
    let kind = envelope["type"].as_str()?;
    let data = if envelope["data"].is_object() {
        &envelope["data"]
    } else {
        &envelope["properties"]
    };
    let sid = || data["sessionID"].as_str().map(str::to_owned);
    let any_sid = || {
        data["sessionID"]
            .as_str()
            .or_else(|| data["session"]["id"].as_str())
            .or_else(|| data["id"].as_str())
            .map(str::to_owned)
    };

    Some(match kind {
        "session.created" | "session.updated" => Event::SessionChanged {
            session_id: any_sid(),
            has_parent: !data["parentID"].is_null() || !data["session"]["parentID"].is_null(),
        },
        "session.metadata.updated" => {
            let shown = !data["metadata"]["mia_shown"].is_null()
                || !data["session"]["metadata"]["mia_shown"].is_null();
            if !shown {
                return Some(Event::Other);
            }
            let session_id = data["sessionID"]
                .as_str()
                .or_else(|| data["session"]["id"].as_str())?
                .to_owned();
            Event::SessionShown { session_id }
        }
        "session.inbox.enqueued" => {
            let background_shell = (data["item"]["type"].as_str() == Some("synthetic"))
                .then(|| data["item"]["payload"]["text"].as_str())
                .flatten()
                .filter(|text| text.starts_with("<background-result "))
                .and_then(background_shell_id)
                .map(str::to_owned);
            Event::InboxEnqueued {
                session_id: sid()?,
                inbox_id: data["inboxID"].as_str().map(str::to_owned),
                background_shell,
            }
        }
        "session.inbox.delivered" => Event::InboxDelivered {
            session_id: sid()?,
            inbox_id: data["inboxID"].as_str().map(str::to_owned),
        },
        "command.updated" | "skill.updated" => Event::CommandsChanged,
        "session.execution.started" => Event::ExecutionStarted { session_id: sid()? },
        "session.step.started" => {
            let model = match (
                data["model"]["providerID"].as_str(),
                data["model"]["id"].as_str(),
            ) {
                (Some(provider), Some(model)) => Some(format!("{provider}/{model}")),
                _ => None,
            };
            Event::StepStarted {
                session_id: sid()?,
                model,
            }
        }
        "session.step.first-token" => Event::StepFirstToken { session_id: sid()? },
        "session.text.delta" => Event::TextDelta {
            session_id: sid()?,
            delta: data["delta"].as_str()?.to_owned(),
        },
        "session.reasoning.delta" => Event::ReasoningDelta {
            session_id: sid()?,
            delta: data["delta"].as_str()?.to_owned(),
        },
        "session.tool.input.started" => Event::ToolInputStarted {
            session_id: sid()?,
            id: data["id"].as_str()?.to_owned(),
            name: data["name"].as_str()?.to_owned(),
        },
        "session.tool.called" => Event::ToolCalled {
            session_id: sid()?,
            id: data["id"].as_str()?.to_owned(),
            tool: data["tool"].as_str().map(str::to_owned),
            input: data["input"].clone(),
        },
        "session.tool.progress" => Event::ToolProgress {
            session_id: sid()?,
            id: data["id"].as_str()?.to_owned(),
            shell_id: data["metadata"]["shellID"].as_str().map(str::to_owned),
            delta: data["delta"].as_str().map(str::to_owned),
            output: data["metadata"]["output"].as_str().map(str::to_owned),
        },
        "shell.created" => {
            let info = &data["info"];
            Event::ShellCreated {
                shell_id: info["id"].as_str()?.to_owned(),
                session_id: info["metadata"]["sessionID"].as_str()?.to_owned(),
                call_id: info["metadata"]["callID"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                file: info["file"].as_str().map(PathBuf::from),
            }
        }
        "shell.output" => Event::ShellOutput {
            shell_id: data["id"]
                .as_str()
                .or_else(|| data["shellID"].as_str())?
                .to_owned(),
            delta: data["delta"].as_str()?.to_owned(),
        },
        "shell.exited" => {
            let shell_id = data["id"]
                .as_str()
                .or_else(|| data["shellID"].as_str())?
                .to_owned();
            let exit = data["exit"].as_i64().unwrap_or(0);
            let status_failed = data["status"]
                .as_str()
                .is_some_and(|s| matches!(s, "killed" | "error" | "cancelled"));
            Event::ShellExited {
                shell_id,
                succeeded: exit == 0 && !status_failed,
            }
        }
        "session.shell.started" => Event::UsersShellStarted {
            session_id: sid()?,
            shell_id: data["shell"]["id"].as_str()?.to_owned(),
        },
        "session.shell.ended" => {
            let shell = &data["shell"];
            let end = match (shell["status"].as_str(), shell["exit"].as_i64()) {
                (Some("killed"), _) => ToolEnd::Canceled,
                (_, Some(0)) => ToolEnd::Succeeded,
                _ => ToolEnd::Failed,
            };
            let output = data["output"]["output"].as_str();
            Event::UsersShellEnded {
                shell_id: shell["id"].as_str()?.to_owned(),
                end,
                // Of one that was killed OpenCode only says that there is none any more.
                output: output
                    .filter(|_| end != ToolEnd::Canceled)
                    .unwrap_or_default()
                    .to_owned(),
            }
        }
        "session.tool.success" => Event::ToolSuccess {
            session_id: sid()?,
            id: data["id"].as_str()?.to_owned(),
            content: data["content"].clone(),
            metadata: data["metadata"].clone(),
        },
        "session.tool.failed" => Event::ToolFailed {
            session_id: sid()?,
            id: data["id"].as_str()?.to_owned(),
            reason: error_text(&data["error"]),
            permission_error: data["error"]["name"]
                .as_str()
                .is_some_and(|name| name.contains("Permission")),
        },
        "permission.asked" => {
            let req_id = data["id"].as_str()?.to_owned();
            let call_id = data["source"]["id"]
                .as_str()
                .or_else(|| data["toolCallID"].as_str())
                .unwrap_or(&req_id)
                .to_owned();
            // It names a rule once for each command of a line.
            let mut save = string_list(&data["save"]);
            let mut named = HashSet::new();
            save.retain(|rule| named.insert(rule.clone()));
            Event::PermissionAsked(PermissionRequest {
                session_id: sid()?,
                req_id,
                call_id,
                action: data["action"].as_str().unwrap_or_default().to_owned(),
                resources: string_list(&data["resources"]),
                save,
            })
        }
        "permission.replied" => Event::PermissionReplied {
            req_id: data["requestID"]
                .as_str()
                .or_else(|| data["id"].as_str())?
                .to_owned(),
            rejected: data["reply"].as_str() == Some("reject"),
        },
        "form.created" => {
            let form = if data["form"].is_object() {
                &data["form"]
            } else {
                data
            };
            let fields = form["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|field| WireFormField {
                    key: field["key"].as_str().unwrap_or("q0").to_owned(),
                    multiselect: field["type"].as_str() == Some("multiselect"),
                    question: field["description"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .or_else(|| field["title"].as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    options: field["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|opt| WireFormOption {
                            text: opt["label"]
                                .as_str()
                                .or_else(|| opt["value"].as_str())
                                .unwrap_or_default()
                                .to_owned(),
                            detail: opt["description"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned),
                        })
                        .collect(),
                })
                .collect();
            Event::FormCreated(FormRequest {
                session_id: form["sessionID"].as_str()?.to_owned(),
                form_id: form["id"].as_str()?.to_owned(),
                fields,
            })
        }
        "form.replied" | "form.cancelled" => Event::FormClosed {
            form_id: data["formID"]
                .as_str()
                .or_else(|| data["form"]["id"].as_str())
                .or_else(|| data["id"].as_str())?
                .to_owned(),
        },
        "session.step.ended" => {
            let tokens = &data["tokens"];
            let input = tokens["input"].as_u64().unwrap_or(0)
                + tokens["cache"]["write"].as_u64().unwrap_or(0);
            let cached = tokens["cache"]["read"].as_u64().unwrap_or(0);
            let output =
                tokens["output"].as_u64().unwrap_or(0) + tokens["reasoning"].as_u64().unwrap_or(0);
            let total = tokens["total"]
                .as_u64()
                .filter(|&n| n > 0)
                .unwrap_or(input + cached + output);
            Event::StepEnded {
                session_id: sid()?,
                input,
                cached,
                output,
                total,
            }
        }
        "session.retry.scheduled" => {
            let reason = error_text(&data["error"]);
            Event::RetryScheduled {
                session_id: sid()?,
                reason: if reason.is_empty() {
                    "Retrying request".into()
                } else {
                    reason
                },
            }
        }
        "session.compaction.ended" | "session.compacted" => Event::Compacted { session_id: sid()? },
        "session.compaction.failed" => Event::NotCompacted {
            session_id: sid()?,
            is_wanted: data["reason"] == "manual",
            reason: error_text(&data["error"]),
        },
        "session.execution.succeeded" => Event::ExecutionSucceeded { session_id: sid()? },
        "session.execution.interrupted" => Event::ExecutionInterrupted { session_id: sid()? },
        "session.execution.failed" => Event::ExecutionFailed {
            session_id: sid()?,
            reason: error_text(&data["error"]),
        },
        _ => Event::Other,
    })
}

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|it| it.as_str().map(str::to_owned))
        .collect()
}

fn background_shell_id(text: &str) -> Option<&str> {
    let header = text.strip_prefix("<background-result ")?.lines().next()?;
    let rest = header.split("id=\"").nth(1)?;
    rest.split('"').next()
}

pub fn error_text(error: &Value) -> String {
    for candidate in [
        &error["data"]["message"],
        &error["message"],
        &error["error"],
        error,
    ] {
        if let Some(text) = candidate.as_str()
            && !text.is_empty()
        {
            return text.replace("\r\n", "\n").trim_end().to_owned();
        }
    }
    String::new()
}

pub fn error_message(status: u16, body: &Value) -> String {
    for candidate in [
        &body["error"]["data"]["message"],
        &body["error"]["message"],
        &body["data"]["message"],
        &body["message"],
        &body["error"],
    ] {
        if let Some(text) = candidate.as_str()
            && !text.is_empty()
        {
            return text.to_owned();
        }
    }
    match body {
        Value::String(text) if !text.is_empty() => text.clone(),
        _ => format!("OpenCode server returned HTTP {status}"),
    }
}
