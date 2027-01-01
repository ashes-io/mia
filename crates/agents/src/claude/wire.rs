//! What Claude Code writes in its stream-json format, as far as mia uses it.

use std::collections::HashMap;

use mia_domain::InputId;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Line {
    System(System),
    /// How far a message sent to it has come.
    CommandLifecycle {
        command_uuid: InputId,
        state: Lifecycle,
    },
    StreamEvent {
        event: StreamEvent,
        parent_tool_use_id: Option<String>,
    },
    /// A finished block of the model's answer.
    Assistant {
        message: Message,
        parent_tool_use_id: Option<String>,
        /// The text is an error message, which the result repeats.
        #[serde(default)]
        is_api_error_message: bool,
    },
    /// What tools gave back.
    User(ToolResults),
    /// The end of a turn.
    Result(TurnResult),
    /// How the user's subscription stands.
    RateLimitEvent {
        rate_limit_info: RateLimit,
    },
    ControlRequest {
        request_id: String,
        request: ControlRequest,
    },
    ControlCancelRequest {
        request_id: String,
    },
    ControlResponse {
        response: ControlResponse,
    },
    #[serde(other)]
    Other,
}

/// What Claude Code says about itself when it begins.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Greeting {
    pub commands: Vec<Offered>,
    /// Those to which the user can have work given.
    pub agents: Vec<Subagent>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Subagent {
    pub name: String,
    pub description: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Offered {
    pub name: String,
    /// What it is for. That of a skill is meant for the model, and long.
    pub description: String,
    /// The same for people, if there is a difference.
    pub menu_description: Option<String>,
    pub argument_hint: String,
}

#[derive(Deserialize)]
pub struct RateLimit {
    pub status: LimitStatus,
    /// In seconds since 1970.
    #[serde(rename = "resetsAt")]
    pub resets_at: Option<i64>,
}

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitStatus {
    Rejected,
    #[serde(other)]
    Allowed,
}

#[derive(Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum System {
    /// Opens every turn.
    Init {
        session_id: String,
        #[serde(default)]
        model: String,
    },
    SessionStateChanged {
        state: SessionState,
    },
    ApiRetry {
        attempt: u32,
        max_retries: u32,
        retry_delay_ms: u64,
        error_status: Option<u16>,
        error: String,
    },
    CompactBoundary,
    /// Another model answered, because the chosen one refused.
    ModelRefusalFallback {
        content: String,
    },
    ModelRefusalNoFallback {
        content: String,
    },
    Informational {
        content: String,
        level: Level,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    Running,
    RequiresAction,
}

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    #[serde(other)]
    Higher,
}

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lifecycle {
    Started,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    MessageStart {
        message: Message,
    },
    ContentBlockDelta {
        delta: Delta,
    },
    MessageDelta {
        usage: Tokens,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
pub enum Delta {
    #[serde(rename = "text_delta")]
    Text { text: String },
    #[serde(rename = "thinking_delta")]
    Thinking { thinking: String },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub struct Message {
    pub model: String,
    pub content: Vec<Block>,
    pub usage: Tokens,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
pub struct Tokens {
    pub input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Deserialize)]
pub struct ToolResults {
    pub message: UserMessage,
    pub parent_tool_use_id: Option<String>,
    /// The result as data. Its shape depends on the tool.
    #[serde(default)]
    pub tool_use_result: Value,
    #[serde(default)]
    pub tool_result_meta: Vec<ResultMeta>,
}

#[derive(Deserialize)]
pub struct UserMessage {
    /// Text, or a list of `UserBlock`.
    pub content: Value,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserBlock {
    ToolResult {
        tool_use_id: String,
        #[serde(default)]
        content: Value,
        #[serde(default)]
        is_error: bool,
    },
    #[serde(other)]
    Other,
}

/// How a tool call ended, beyond success or failure.
#[derive(Deserialize)]
pub struct ResultMeta {
    pub id: String,
    pub permission_decision: Option<Decision>,
    pub call_ended: Option<String>,
}

#[derive(Deserialize)]
pub struct Decision {
    pub decision: String,
}

#[derive(Deserialize)]
pub struct TurnResult {
    /// Holds for every kind of failure. The subtype does not: it can say `success` all the same.
    pub is_error: bool,
    pub terminal_reason: Option<String>,
    /// The error, if there was one while asking the model.
    pub result: Option<String>,
    /// Any other errors.
    #[serde(default)]
    pub errors: Vec<String>,
    pub startup_failure_reason: Option<String>,
    /// The kind of an error there was while asking the model.
    pub api_error: Option<String>,
    /// What the turn used, without subagents and answers that were cut off.
    pub usage: Tokens,
    /// What the turn used by model, with everything. Not in every version.
    pub model_usage_since_last_result: Option<HashMap<String, ModelUsage>>,
    /// What the session has used so far, by model.
    #[serde(default, rename = "modelUsage")]
    pub model_usage: HashMap<String, ModelUsage>,
}

impl TurnResult {
    /// What went wrong, if anything did.
    pub fn complaint(self) -> String {
        self.result.unwrap_or_else(|| self.errors.join("\n"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub context_window: u64,
}

/// What Claude Code asks mia. It waits for the answer.
#[derive(Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum ControlRequest {
    CanUseTool(PermissionRequest),
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub struct PermissionRequest {
    pub tool_name: String,
    pub tool_use_id: String,
    pub input: Value,
    pub decision_reason: Option<String>,
    #[serde(default)]
    pub permission_suggestions: Vec<Value>,
    #[serde(default)]
    pub suppress_always_allow_rule: bool,
}

/// The answer to something mia asked.
#[derive(Deserialize)]
pub struct ControlResponse {
    pub request_id: String,
    #[serde(default)]
    pub response: Value,
    pub error: Option<String>,
}

/// A model on offer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub value: String,
    pub display_name: String,
    #[serde(default)]
    pub supported_effort_levels: Vec<String>,
    #[serde(default)]
    pub supports_fast_mode: bool,
}
