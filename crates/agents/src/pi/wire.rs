//! What Pi and mia's extension in it write, as far as mia reads it.

use mia_domain::{Context, Usage};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Line {
    /// The answer to a command, which says nothing about the work that follows from it.
    Response {
        id: Option<String>,
        error: Option<String>,
        #[serde(default)]
        data: Value,
    },
    AgentStart,
    /// Nothing more comes by itself, neither another attempt nor something that was queued.
    AgentSettled {
        aborted: bool,
    },
    MessageStart {
        message: Message,
    },
    MessageUpdate {
        assistant_message_event: Delta,
    },
    MessageEnd {
        message: Message,
    },
    ToolExecutionStart {
        tool_call_id: String,
        tool_name: String,
        args: Value,
    },
    ToolExecutionUpdate {
        tool_call_id: String,
        partial_result: ToolResult,
    },
    ToolExecutionEnd {
        tool_call_id: String,
        result: ToolResult,
        is_error: bool,
    },
    /// What the user has written for the shell has printed more.
    BashExecutionUpdate {
        id: String,
        delta: String,
    },
    AutoRetryStart {
        attempt: u32,
        max_attempts: u32,
        delay_ms: u64,
        error_message: String,
    },
    CompactionStart {
        reason: CompactionReason,
    },
    CompactionEnd {
        reason: CompactionReason,
        result: Option<Compaction>,
        error_message: Option<String>,
    },
    ExtensionUiRequest {
        id: String,
        #[serde(flatten)]
        request: UiRequest,
    },
    ExtensionError {
        error: String,
    },
    #[serde(other)]
    Other,
}

/// The answer to `get_commands`.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Commands {
    pub commands: Vec<Offered>,
}

#[derive(Deserialize)]
pub struct Offered {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

impl Line {
    pub fn report(self) -> Option<Report> {
        match self {
            Self::ExtensionUiRequest { request, .. } => request.report(),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "role",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Message {
    User,
    Assistant {
        #[serde(default)]
        usage: Tokens,
        stop_reason: String,
        error_message: Option<String>,
    },
    /// What an extension put into the conversation.
    Custom {
        custom_type: String,
        #[serde(default)]
        details: Value,
    },
    #[serde(other)]
    Other,
}

/// None is counted twice.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Tokens {
    pub fn add_to(self, usage: &mut Usage) {
        usage.input += self.input + self.cache_write;
        usage.cached += self.cache_read;
        usage.output += self.output;
    }
}

/// More of a message.
#[derive(Deserialize)]
#[serde(tag = "type")]
pub enum Delta {
    #[serde(rename = "text_delta")]
    Text { delta: String },
    #[serde(rename = "thinking_delta")]
    Thinking { delta: String },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub struct ToolResult {
    #[serde(default)]
    pub content: Vec<Value>,
    #[serde(default)]
    pub details: Value,
}

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionReason {
    /// The user wants it.
    Manual,
    #[serde(other)]
    Other,
}

/// How a command of the user's has ended.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Ran {
    pub output: String,
    pub exit_code: Option<i32>,
    pub cancelled: bool,
}

#[derive(Deserialize)]
pub struct Compaction {
    #[serde(default)]
    pub usage: Tokens,
}

/// What an extension wants of the interface, mia's own among them.
#[derive(Deserialize)]
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UiRequest {
    Select {
        title: String,
        options: Vec<String>,
    },
    Confirm {
        title: String,
        message: String,
    },
    Input {
        title: String,
    },
    Editor {
        title: String,
        prefill: Option<String>,
    },
    Notify {
        message: String,
    },
    SetStatus {
        status_key: String,
        status_text: Option<String>,
    },
    #[serde(other)]
    Other,
}

impl UiRequest {
    /// What mia's extension says goes through the status that extensions can show.
    pub fn report(&self) -> Option<Report> {
        match self {
            Self::SetStatus {
                status_key,
                status_text: Some(text),
            } if status_key == "mia" => serde_json::from_str(text).ok(),
            _ => None,
        }
    }
}

/// What mia's extension says.
#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Report {
    /// Pi is ready for this conversation.
    Session {
        id: String,
        is_new: bool,
    },
    /// A call is about to write a file that does not exist yet.
    Creates {
        id: String,
    },
    /// May this call run?
    Approval {
        id: String,
        tool: String,
        input: Value,
        scope: String,
    },
    /// The user did not let this call run.
    Denied {
        id: String,
    },
    Question {
        id: String,
        question: String,
        answers: Vec<Choice>,
    },
    /// No extension waits for the user any longer.
    DialogsClosed,
    Context(ContextUse),
    Models {
        models: Vec<Model>,
    },
    /// On a terminal: the turn is over in this conversation.
    Settled {
        id: String,
        aborted: bool,
        failure: Option<String>,
        usage: Tokens,
        context: Option<ContextUse>,
    },
}

#[derive(Deserialize)]
pub struct ContextUse {
    model: String,
    used: u64,
    window: Option<u64>,
}

impl From<ContextUse> for Context {
    fn from(it: ContextUse) -> Self {
        Self {
            model: it.model,
            used: it.used,
            window: it.window,
        }
    }
}

#[derive(Deserialize)]
pub struct Choice {
    pub text: String,
    pub detail: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: String,
    pub name: String,
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub levels: Vec<String>,
}
