//! The hooks through which Antigravity CLI tells mia what it says nowhere else, and through which
//! mia has a say.

use std::path::Path;

use mia_bridge::HookOutput;
use mia_domain::PermissionMode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Author, Input, describe::MIA};

/// Right before the model is asked.
pub const PRE_INVOCATION: &str = "PreInvocation";
/// Right before a tool runs, and before the user is asked about it.
pub const PRE_TOOL_USE: &str = "PreToolUse";
/// The turn is over.
pub const STOP: &str = "Stop";

/// The tool through which the model uses those of all servers.
pub const SERVER_TOOL: &str = "call_mcp_tool";

/// The tools that change files. Antigravity CLI itself asks about them in no mode.
const EDITS: [&str; 2] = ["write_file", "edit_file"];

pub fn configuration(mia: &Path) -> Value {
    let mia = quoted(mia);
    let report =
        |event| json!({"type": "command", "command": format!("{mia} hook {event}"), "timeout": 5});
    let before = |tool: &&str| json!({"matcher": tool, "hooks": [report(PRE_TOOL_USE)]});
    let judged: Vec<_> = [SERVER_TOOL].iter().chain(&EDITS).map(before).collect();
    json!({"mia": {
        PRE_INVOCATION: [report(PRE_INVOCATION)],
        PRE_TOOL_USE: judged,
        STOP: [report(STOP)],
    }})
}

/// The path as a word for the shell.
pub fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}

/// What a hook is told.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Report {
    conversation_id: String,
    root_conversation_id: String,
    tool_call: ToolUse,
    termination_reason: String,
    error: String,
    fully_idle: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ToolUse {
    name: String,
    args: Value,
}

impl Report {
    /// It is about the conversation itself, and not about a subagent, which has hooks too.
    pub fn is_of_the_agent(&self) -> bool {
        self.conversation_id == self.root_conversation_id
    }

    /// The name of the conversation.
    pub fn conversation(&self) -> String {
        self.root_conversation_id.clone()
    }

    /// Why the turn has failed, if it has. Nothing else that the agent says tells that.
    pub fn failure(&self) -> Option<&str> {
        (self.termination_reason == "ERROR").then_some(&self.error)
    }

    /// The turn is only not over yet because something that the agent has started still runs.
    pub fn waits(&self) -> bool {
        !self.fully_idle && self.failure().is_none()
    }

    /// What becomes of a tool: those of mia need no approval, and what changes a file needs one
    /// unless the user has said otherwise.
    pub fn verdict(&self, permission: PermissionMode) -> HookOutput {
        let is_edit = EDITS.contains(&&*self.tool_call.name);
        output(&match self.tool_call.args["ServerName"].as_str() {
            Some(MIA) => json!({"decision": "auto_approve"}),
            // With a mere "ask" it still decides by itself, and allows it in its own folders.
            _ if is_edit && permission == PermissionMode::Ask => json!({"decision": "force_ask"}),
            _ => json!({}),
        })
    }
}

/// Gives the model something to read that has come in the meantime.
pub fn inject<'a>(inputs: impl Iterator<Item = &'a Input>) -> HookOutput {
    let step = |input: &Input| match input.author {
        // It takes no pictures here, but can read their files.
        Author::User => json!({"userMessage": input.clone().with_paths().text}),
        // The model is told that these are not the user's words.
        Author::Other => json!({"systemMessage": {"systemMessage": input.text}}),
    };
    output(&json!({"injectSteps": inputs.map(step).collect::<Vec<_>>()}))
}

pub fn output(answer: &Value) -> HookOutput {
    HookOutput {
        stdout: answer.to_string(),
        ..HookOutput::default()
    }
}
