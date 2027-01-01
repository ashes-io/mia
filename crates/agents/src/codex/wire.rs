//! What `codex app-server` says, as far as mia uses it.

use jiff::Timestamp;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::items::Command;

/// One line from the server.
pub enum Message {
    News(News),
    /// It wants something and waits for an answer with this id.
    Request {
        id: Value,
        /// `None` if mia does not know what it wants.
        request: Option<Request>,
    },
    /// The answer to a request of mia's.
    Answer {
        id: Value,
        result: Result<Value, Refusal>,
    },
}

#[derive(Deserialize)]
pub struct Refusal {
    pub message: String,
}

impl<'de> Deserialize<'de> for Message {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        fn read<T: serde::de::DeserializeOwned, E: serde::de::Error>(value: Value) -> Result<T, E> {
            T::deserialize(value).map_err(E::custom)
        }
        let mut message = Value::deserialize(deserializer)?;
        let id = message.get_mut("id").map(Value::take);
        match (id, message.get("method").is_some()) {
            (Some(id), true) => Ok(Self::Request {
                id,
                request: Request::deserialize(message).ok(),
            }),
            (None, _) => read(message).map(Self::News),
            (Some(id), false) => {
                let result = match message.get_mut("error") {
                    Some(error) => Err(read(error.take())?),
                    None => Ok(message["result"].take()),
                };
                Ok(Self::Answer { id, result })
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "method", content = "params", rename_all_fields = "camelCase")]
pub enum News {
    #[serde(rename = "thread/started")]
    ThreadStarted { thread: Thread },
    /// Said about any thread that somebody opens, and when its goal changes.
    #[serde(rename = "thread/goal/cleared", alias = "thread/goal/updated")]
    Goal { thread_id: String },
    #[serde(rename = "turn/started")]
    TurnStarted { thread_id: String, turn: Turn },
    #[serde(rename = "turn/completed")]
    TurnCompleted { thread_id: String, turn: Turn },
    #[serde(rename = "item/started")]
    ItemStarted { turn_id: String, item: Value },
    #[serde(rename = "item/completed")]
    ItemCompleted { turn_id: String, item: Value },
    #[serde(rename = "item/agentMessage/delta")]
    Text { turn_id: String, delta: String },
    /// Reasoning comes in parts, of which each is a paragraph or more.
    #[serde(rename = "item/reasoning/summaryPartAdded")]
    ReasoningPart { turn_id: String, summary_index: u32 },
    #[serde(rename = "item/reasoning/summaryTextDelta")]
    Reasoning { turn_id: String, delta: String },
    #[serde(rename = "item/commandExecution/outputDelta")]
    Output { item_id: String, delta: String },
    #[serde(rename = "turn/plan/updated")]
    Plan { turn_id: String, plan: Value },
    #[serde(rename = "thread/tokenUsage/updated")]
    Usage {
        thread_id: String,
        turn_id: String,
        token_usage: Usage,
    },
    #[serde(rename = "account/rateLimits/updated")]
    Limits { rate_limits: Limits },
    #[serde(rename = "thread/settings/updated")]
    Settings {
        thread_id: String,
        thread_settings: Settings,
    },
    #[serde(rename = "model/rerouted")]
    Rerouted { thread_id: String, to_model: String },
    /// The request to the model failed.
    #[serde(rename = "error")]
    Error {
        turn_id: String,
        error: Failure,
        will_retry: bool,
    },
    #[serde(rename = "serverRequest/resolved")]
    Resolved { request_id: Value },
    #[serde(rename = "warning")]
    Warning { message: String },
    #[serde(rename = "configWarning")]
    ConfigWarning {
        summary: String,
        details: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    /// It is never stored.
    pub ephemeral: bool,
    /// The thread whose subagent it is.
    pub parent_thread_id: Option<String>,
    /// The thread that it began as a copy of.
    pub forked_from_id: Option<String>,
}

/// A skill, which Codex reads when the user names it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub name: String,
    /// What it is for. This is meant for the model, and long.
    pub description: String,
    /// The same for people.
    pub short_description: Option<String>,
    pub path: String,
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: String,
    /// A review runs in a turn within another one, and everything in it goes by that one's name.
    pub root_turn_id: Option<String>,
    pub status: TurnStatus,
    pub error: Option<Failure>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TurnStatus {
    InProgress,
    Completed,
    Interrupted,
    Failed,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub message: String,
    /// What went wrong, where the message only says what Codex does about it.
    pub additional_details: Option<String>,
    /// What kind of failure it is: a word, or an object for some.
    #[serde(default)]
    pub codex_error_info: Value,
}

/// How much of the user's plan is used up, in the two periods for which it is counted.
#[derive(Default, Deserialize)]
pub struct Limits {
    primary: Option<Limit>,
    secondary: Option<Limit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limit {
    used_percent: i32,
    #[serde(deserialize_with = "jiff::fmt::serde::timestamp::second::optional::deserialize")]
    resets_at: Option<Timestamp>,
}

impl Limits {
    /// When the user can go on, if nothing is left and the end of that is known.
    pub fn end(&self) -> Option<Timestamp> {
        let limits = [&self.primary, &self.secondary].into_iter().flatten();
        let reached = limits.filter(|limit| limit.used_percent >= 100);
        let ends: Option<Vec<_>> = reached.map(|limit| limit.resets_at).collect();
        ends?.into_iter().max()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// What the thread has used in all its life.
    pub total: Tokens,
    /// What the last request to the model used.
    pub last: Tokens,
    pub model_context_window: Option<u64>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub total_tokens: u64,
    /// Those from the cache are among them.
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
}

/// What applies to a thread from the next turn on.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub model: String,
    pub approval_policy: Value,
    pub active_permission_profile: Option<PermissionProfile>,
    pub collaboration_mode: Value,
    pub service_tier: Option<String>,
}

#[derive(Clone, Deserialize)]
pub struct PermissionProfile {
    pub id: String,
}

/// What the user has to answer.
#[derive(Deserialize)]
#[serde(tag = "method", content = "params", rename_all_fields = "camelCase")]
pub enum Request {
    #[serde(rename = "item/commandExecution/requestApproval")]
    Command(CommandApproval),
    #[serde(rename = "item/fileChange/requestApproval")]
    FileChange {
        item_id: String,
        reason: Option<String>,
    },
    #[serde(rename = "mcpServer/elicitation/request")]
    Elicitation {
        server_name: String,
        message: Option<String>,
        #[serde(default, rename = "_meta")]
        meta: Value,
    },
    #[serde(rename = "item/tool/requestUserInput")]
    Questions { questions: Vec<Question> },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandApproval {
    pub item_id: String,
    pub reason: Option<String>,
    #[serde(flatten)]
    pub command: Command,
    /// Then this is not about the command, but about a server that it wants to reach.
    pub network_approval_context: Option<Network>,
    pub available_decisions: Vec<Value>,
}

#[derive(Deserialize)]
pub struct Network {
    pub host: String,
}

#[derive(Deserialize)]
pub struct Question {
    pub id: String,
    pub question: String,
    pub options: Option<Vec<Choice>>,
}

#[derive(Deserialize)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

/// The part of the user's configuration that says which model works, and how.
#[derive(Default, Deserialize)]
pub struct Config {
    pub model: Option<String>,
    pub model_reasoning_effort: Option<String>,
    pub service_tier: Option<String>,
}

/// A model on offer.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub model: String,
    pub display_name: String,
    pub supported_reasoning_efforts: Vec<Effort>,
    pub default_reasoning_effort: String,
    pub service_tiers: Vec<ServiceTier>,
    pub default_service_tier: Option<String>,
    pub is_default: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effort {
    pub reasoning_effort: String,
}

#[derive(Deserialize)]
pub struct ServiceTier {
    pub id: String,
    pub name: String,
}
