//! What Codex does, item by item, in the words that all agents share.

use mia_domain::{
    ChangeKind, FileChange, Hunk, InputId, Line, Passage, ToolCall, ToolEnd, ToolKind,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::describe;

/// The namespace that marks what mia passes on to the model.
pub const MIA: &str = "mia";

pub enum Item {
    /// The model has got the user's words.
    Read(InputId),
    /// The model has got this text, which is not the user's.
    Delivered(String),
    Said(Passage),
    Compacted,
    Tool(Tool),
}

pub struct Tool {
    pub call: ToolCall,
    pub end: ToolEnd,
    pub output: String,
    /// The process of a command, by the name under which the server can stop it.
    pub process: Option<String>,
}

/// Tools of its own, with the field that says best what a call is about. Any other is shown by the
/// name of its kind.
const KNOWN: [(&str, ToolKind, &str); 5] = [
    ("collabAgentToolCall", ToolKind::Other, "prompt"),
    ("imageGeneration", ToolKind::Other, "revisedPrompt"),
    ("imageView", ToolKind::Read, "path"),
    ("subAgentActivity", ToolKind::Other, "agentPath"),
    ("webSearch", ToolKind::Search, "query"),
];

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Wire {
    UserMessage {
        client_id: Option<InputId>,
    },
    FunctionCallOutput {
        namespace: Option<String>,
        output: Value,
    },
    AgentMessage {
        text: String,
    },
    Plan {
        text: String,
    },
    Reasoning {
        summary: Vec<String>,
        content: Vec<String>,
    },
    ContextCompaction,
    /// What the user's hooks tell the model.
    HookPrompt,
    CommandExecution {
        id: String,
        status: Status,
        process_id: Option<String>,
        aggregated_output: Option<String>,
        #[serde(flatten)]
        command: Command,
    },
    FileChange {
        id: String,
        status: Status,
        changes: Vec<Change>,
    },
    McpToolCall {
        id: String,
        status: Status,
        server: String,
        tool: String,
        arguments: Value,
        result: Option<ToolResult>,
        error: Option<ToolError>,
    },
    #[serde(untagged)]
    Other {
        id: String,
        #[serde(rename = "type")]
        kind: String,
        status: Option<Status>,
        #[serde(flatten)]
        fields: Map<String, Value>,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    Failed,
    Declined,
    Interrupted,
    #[serde(other)]
    Fine,
}

impl From<Status> for ToolEnd {
    fn from(status: Status) -> Self {
        match status {
            Status::Failed => Self::Failed,
            Status::Declined => Self::Denied,
            Status::Interrupted => Self::Canceled,
            Status::Fine => Self::Succeeded,
        }
    }
}

/// A command in the words of the shell, also as part of a request for approval.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    command: Option<String>,
    cwd: Option<String>,
    #[serde(default)]
    command_actions: Option<Vec<Action>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Action {
    Read,
    ListFiles,
    Search,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
struct Change {
    path: String,
    kind: ChangeType,
    /// The whole content of a file that is new or gone, and otherwise a unified diff.
    diff: String,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ChangeType {
    Add,
    Delete,
    Update { move_path: Option<String> },
}

#[derive(Deserialize)]
struct ToolResult {
    content: Vec<Value>,
}

#[derive(Deserialize)]
struct ToolError {
    message: String,
}

/// `None` if there is nothing in it for the user.
pub fn read(item: Value) -> Option<Item> {
    let mut process = None;
    let (call, status, output) = match Wire::deserialize(item).ok()? {
        Wire::UserMessage { client_id } => return client_id.map(Item::Read),
        Wire::FunctionCallOutput { namespace, output } => {
            let text = output
                .as_str()
                .filter(|_| namespace.as_deref() == Some(MIA));
            return text.map(|text| Item::Delivered(text.into()));
        }
        Wire::AgentMessage { text } | Wire::Plan { text } => {
            return Some(Item::Said(Passage::Text(text)));
        }
        Wire::Reasoning { summary, content } => {
            let parts = if summary.is_empty() { content } else { summary };
            return Some(Item::Said(Passage::Reasoning(parts.join(PARAGRAPH))));
        }
        Wire::ContextCompaction => return Some(Item::Compacted),
        Wire::HookPrompt => return None,
        Wire::CommandExecution {
            id,
            status,
            process_id,
            aggregated_output,
            command,
        } => {
            process = process_id;
            let output = aggregated_output.unwrap_or_default();
            (command.call(id), status, output)
        }
        Wire::FileChange {
            id,
            status,
            changes,
        } => (edit(id, changes), status, String::new()),
        Wire::McpToolCall {
            id,
            status,
            server,
            tool,
            arguments,
            result,
            error,
        } => {
            let content = result.map_or(Vec::new(), |result| result.content);
            let texts = content.iter().filter_map(|block| block["text"].as_str());
            let error = error.as_ref().map(|error| &*error.message);
            let output: Vec<_> = texts.chain(error).collect();
            let call = mcp_call(id, &server, &tool, &arguments);
            (call, status, output.join("\n"))
        }
        Wire::Other {
            id,
            kind,
            status,
            mut fields,
        } => {
            fields.retain(|name, value| !value.is_null() && !name.ends_with("AtMs"));
            let known = KNOWN.iter().find(|(known, ..)| *known == kind);
            let title = known.and_then(|(.., field)| fields.get(*field)?.as_str());
            let call = ToolCall {
                id,
                kind: known.map_or(ToolKind::Other, |(_, kind, _)| *kind),
                title: title.unwrap_or(&kind).into(),
                input: describe::input(&fields.into()),
                changes: Vec::new(),
            };
            (call, status.unwrap_or(Status::Fine), String::new())
        }
    };
    Some(Item::Tool(Tool {
        call,
        end: status.into(),
        output,
        process,
    }))
}

/// Between two parts of a train of thought.
pub const PARAGRAPH: &str = "\n\n";

impl Command {
    pub fn call(self, id: String) -> ToolCall {
        let Self {
            command,
            cwd,
            command_actions,
        } = self;
        let command = command.unwrap_or_default();
        let actions = command_actions.unwrap_or_default();
        let kind = match &actions[..] {
            [Action::Read] => ToolKind::Read,
            [Action::Search | Action::ListFiles] => ToolKind::Search,
            _ => ToolKind::Run,
        };
        ToolCall {
            id,
            kind,
            title: script(&command).unwrap_or_else(|| command.clone()),
            input: describe::input(&json!({"command": command, "folder": cwd})),
            changes: Vec::new(),
        }
    }
}

/// What a shell is told to do, if the command is a call of one.
fn script(command: &str) -> Option<String> {
    let words: [String; 3] = shlex::split(command)?.try_into().ok()?;
    let [_, flag, script] = words;
    ["-c", "-lc"].contains(&&*flag).then_some(script)
}

pub fn mcp_call(id: String, server: &str, tool: &str, arguments: &Value) -> ToolCall {
    ToolCall {
        id,
        kind: ToolKind::Other,
        title: format!("{server}: {tool}"),
        input: describe::input(arguments),
        changes: Vec::new(),
    }
}

fn edit(id: String, changes: Vec<Change>) -> ToolCall {
    let changes: Vec<_> = changes.into_iter().map(FileChange::from).collect();
    let paths: Vec<_> = changes.iter().map(|change| &*change.path).collect();
    ToolCall {
        id,
        kind: ToolKind::Edit,
        title: paths.join(", "),
        input: String::new(),
        changes,
    }
}

impl From<Change> for FileChange {
    fn from(Change { path, kind, diff }: Change) -> Self {
        let whole = |line: fn(String) -> Line| Hunk {
            start: None,
            lines: diff.lines().map(|text| line(text.into())).collect(),
        };
        let (path, kind, hunks) = match kind {
            ChangeType::Add => (path, ChangeKind::Created, vec![whole(Line::Added)]),
            ChangeType::Delete => (path, ChangeKind::Deleted, vec![whole(Line::Removed)]),
            ChangeType::Update { move_path: None } => (path, ChangeKind::Edited, hunks(&diff)),
            ChangeType::Update {
                move_path: Some(new),
            } => (new, ChangeKind::Moved { from: path }, hunks(&diff)),
        };
        Self { path, kind, hunks }
    }
}

/// Reads a unified diff.
fn hunks(diff: &str) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    for line in diff.lines() {
        if let Some(header) = line.strip_prefix("@@") {
            hunks.push(Hunk {
                start: start(header),
                lines: Vec::new(),
            });
            continue;
        }
        let (Some(hunk), Some((sign, text))) = (hunks.last_mut(), line.split_at_checked(1)) else {
            continue;
        };
        let line = match sign {
            " " => Line::Same,
            "+" => Line::Added,
            "-" => Line::Removed,
            _ => continue,
        };
        hunk.lines.push(line(text.into()));
    }
    hunks
}

/// The first lines from a header such as ` -3,7 +3,8 @@`.
fn start(header: &str) -> Option<(u32, u32)> {
    let mut words = header.split_whitespace();
    let mut first = |sign| {
        let range = words.next()?.strip_prefix(sign)?;
        range.split(',').next()?.parse().ok()
    };
    Some((first('-')?, first('+')?))
}
