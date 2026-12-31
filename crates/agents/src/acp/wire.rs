//! What an agent says, as far as mia listens. The protocol lets agents say more than that.

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

/// A line in either direction.
#[derive(Deserialize)]
pub struct Message {
    pub id: Option<Value>,
    pub method: Option<String>,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub result: Value,
    pub error: Option<Refusal>,
}

/// Why the other side did not do what it was asked to.
#[derive(Deserialize)]
pub struct Refusal {
    pub code: i32,
    pub message: String,
    #[serde(default)]
    pub data: Value,
}

impl Refusal {
    pub const NO_SUCH_METHOD: i32 = -32601;
    pub const INVALID: i32 = -32602;
    pub const NOT_FOUND: i32 = -32002;
    pub const CANCELED: i32 = -32800;

    pub fn words(&self) -> String {
        match &self.data {
            Value::Null => self.message.clone(),
            data => format!("{}\n{}", self.message, crate::describe::input(data)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Introduction {
    pub protocol_version: u32,
    #[serde(default)]
    pub agent_capabilities: AgentCapabilities,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentCapabilities {
    pub load_session: bool,
    pub prompt_capabilities: PromptCapabilities,
    pub session_capabilities: SessionCapabilities,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PromptCapabilities {
    pub image: bool,
}

/// A capability is there if it is an object, even an empty one.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionCapabilities {
    pub resume: Option<Value>,
    pub delete: Option<Value>,
    pub system_prompt: Option<Value>,
}

#[derive(Deserialize)]
#[serde(
    tag = "sessionUpdate",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SessionUpdate {
    AgentMessageChunk(Chunk),
    AgentThoughtChunk(Chunk),
    ToolCall(Tool),
    ToolCallUpdate(Tool),
    Plan {
        entries: Value,
    },
    UsageUpdate {
        used: u64,
        size: u64,
    },
    ConfigOptionUpdate {
        config_options: Value,
    },
    AvailableCommandsUpdate {
        available_commands: Vec<AvailableCommand>,
    },
    Notice {
        title: String,
        description: Option<String>,
    },
    CompactionUpdate {
        status: Status,
        error: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub struct AvailableCommand {
    pub name: String,
    pub description: String,
    pub input: Option<CommandInput>,
}

#[derive(Deserialize)]
pub struct CommandInput {
    #[serde(default)]
    pub hint: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chunk {
    pub content: Block,
    /// Chunks with the same one belong together.
    pub message_id: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    #[serde(other)]
    Other,
}

/// A tool call, as far as the agent has described it.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tool {
    pub tool_call_id: String,
    pub name: Option<String>,
    pub title: Option<String>,
    pub kind: Option<Kind>,
    pub status: Option<Status>,
    pub content: Option<Vec<ToolContent>>,
    pub raw_input: Option<Value>,
    pub raw_output: Option<Value>,
}

impl Tool {
    /// Takes over what an update says. Whatever it leaves out stays as it was.
    pub fn update(&mut self, news: Self) {
        fn take<T>(old: &mut Option<T>, new: Option<T>) {
            if new.is_some() {
                *old = new;
            }
        }
        self.tool_call_id = news.tool_call_id;
        take(&mut self.name, news.name);
        take(&mut self.title, news.title);
        take(&mut self.kind, news.kind);
        take(&mut self.status, news.status);
        take(&mut self.content, news.content);
        take(&mut self.raw_input, news.raw_input);
        take(&mut self.raw_output, news.raw_output);
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Fetch,
    /// Asks something of mia. No agent says so by itself.
    #[serde(skip)]
    Mia,
    #[serde(other)]
    Other,
}

/// How far a tool call or a compaction is.
#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Completed,
    Failed,
    #[serde(other)]
    Open,
}

#[derive(Clone, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ToolContent {
    Content {
        content: Block,
    },
    Diff {
        path: String,
        old_text: Option<String>,
        new_text: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    pub tool_call: Tool,
    pub options: Vec<PermissionOption>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: PermissionKind,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

/// Something about a session that can be chosen. Changing one can change the others.
#[derive(Clone, Deserialize)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    #[serde(flatten)]
    pub kind: ConfigKind,
}

#[derive(Clone, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ConfigKind {
    Select {
        current_value: String,
        options: Vec<Offer>,
    },
    Boolean {
        current_value: bool,
    },
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub enum Offer {
    Group { options: Vec<OfferedValue> },
    Single(OfferedValue),
}

#[derive(Clone, Deserialize)]
pub struct OfferedValue {
    pub value: String,
    pub name: String,
}

/// The items of a list that mia understands. Later versions of the protocol may add others.
pub fn known<T: DeserializeOwned>(list: &Value) -> Vec<T> {
    let items = list.as_array().into_iter().flatten();
    items.filter_map(|item| T::deserialize(item).ok()).collect()
}

pub fn request(id: u64, method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

pub fn notification(method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

pub fn answer(request: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": request, "result": result})
}

pub fn refusal(request: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": request, "error": {"code": code, "message": message}})
}

pub fn unsupported(request: &Value) -> Value {
    refusal(
        request,
        Refusal::NO_SUCH_METHOD,
        "Mia does not support this",
    )
}

pub fn invalid(request: &Value) -> Value {
    refusal(request, Refusal::INVALID, "Mia cannot read this")
}
