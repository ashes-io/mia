//! Pi's tools in the words that all agents share.

use mia_domain::{ChangeKind, FileChange, Hunk, ToolCall, ToolKind};
use serde::Deserialize;
use serde_json::Value;

use super::wire::ToolResult;
use crate::describe;

/// The tool of mia's extension through which the model asks the user something.
pub const QUESTION: &str = "mia_question";

/// Its own tools, with the field that says best what a call is about. Any other tool is shown by
/// its name.
const KNOWN: [(&str, ToolKind, &str); 8] = [
    ("bash", ToolKind::Run, "command"),
    ("edit", ToolKind::Edit, "path"),
    ("find", ToolKind::Search, "pattern"),
    ("grep", ToolKind::Search, "pattern"),
    ("ls", ToolKind::Read, "path"),
    ("powershell", ToolKind::Run, "command"),
    ("read", ToolKind::Read, "path"),
    ("write", ToolKind::Edit, "path"),
];

pub fn call(id: String, name: &str, input: &Value) -> ToolCall {
    let known = KNOWN.iter().find(|(known, ..)| *known == name);
    let (kind, title) = match known {
        Some((_, kind, field)) => (*kind, input[field].as_str()),
        None => (ToolKind::Other, None),
    };
    ToolCall {
        id,
        kind,
        title: title.map_or_else(|| describe::tool_name(name), Into::into),
        input: describe::input(input),
        changes: plan(name, input).into_iter().collect(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edit {
    old_text: String,
    new_text: String,
}

/// What a call is going to change. That a file is new is only known where Pi runs.
fn plan(name: &str, input: &Value) -> Option<FileChange> {
    let hunks = match name {
        "write" => vec![describe::all_new(input["content"].as_str()?)],
        "edit" => {
            let edits = Vec::<Edit>::deserialize(&input["edits"]).ok()?;
            let hunks = |edit: Edit| describe::hunks(&edit.old_text, &edit.new_text);
            // These lines are counted from the start of the excerpt, not of the file.
            let unplaced = |hunk: Hunk| Hunk {
                start: None,
                ..hunk
            };
            edits.into_iter().flat_map(hunks).map(unplaced).collect()
        }
        _ => return None,
    };
    Some(FileChange {
        path: input["path"].as_str()?.into(),
        kind: ChangeKind::Edited,
        hunks,
    })
}

/// Takes note that the file a call writes does not exist yet.
pub fn creates(call: &mut ToolCall) {
    for change in &mut call.changes {
        change.kind = ChangeKind::Created;
    }
}

/// Puts what an edit has really done in place of what was planned.
pub fn done(call: &mut ToolCall, result: &ToolResult) {
    if let ([change], Some(diff)) = (&mut call.changes[..], result.details["patch"].as_str()) {
        change.hunks = describe::patch(diff);
    }
}

/// What a tool gave back, for the user to read. Pictures are left out.
pub fn output(result: &ToolResult) -> String {
    let texts = result.content.iter().filter_map(|it| it["text"].as_str());
    texts.collect::<Vec<_>>().join("\n")
}
