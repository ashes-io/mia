//! Claude Code's tools in the words that all agents share.

use std::path::Path;

use mia_domain::{ChangeKind, Decision, FileChange, Hunk, Line, ToolCall, ToolEnd, ToolKind};
use serde::Deserialize;
use serde_json::Value;

use super::wire::ResultMeta;
use crate::describe;

/// Through this tool the model asks the user something.
pub const ASK_USER: &str = "AskUserQuestion";

/// Its own tools, with the field that says best what a call is about. Any other tool is shown by
/// its name.
const KNOWN: [(&str, ToolKind, &str); 11] = [
    ("Agent", ToolKind::Other, "description"),
    ("Bash", ToolKind::Run, "command"),
    ("Edit", ToolKind::Edit, "file_path"),
    ("Glob", ToolKind::Search, "pattern"),
    ("Grep", ToolKind::Search, "pattern"),
    ("NotebookEdit", ToolKind::Edit, "notebook_path"),
    ("Read", ToolKind::Read, "file_path"),
    ("Task", ToolKind::Other, "description"),
    ("WebFetch", ToolKind::Fetch, "url"),
    ("WebSearch", ToolKind::Search, "query"),
    ("Write", ToolKind::Edit, "file_path"),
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
        title: title.map_or_else(|| readable(name), Into::into),
        input: describe::input(input),
        changes: plan(name, input).into_iter().collect(),
    }
}

/// Tools of MCP servers are named `mcp__<server>__<tool>`.
fn readable(name: &str) -> String {
    let parts = name
        .strip_prefix("mcp__")
        .and_then(|name| name.split_once("__"));
    parts.map_or_else(|| name.into(), |(server, tool)| format!("{server}: {tool}"))
}

/// What a call is going to change.
fn plan(name: &str, input: &Value) -> Option<FileChange> {
    let text = |field: &str| input[field].as_str();
    let path = text("file_path")?;
    let (kind, hunks) = match name {
        "Write" if Path::new(path).exists() => {
            (ChangeKind::Edited, vec![all_new(text("content")?)])
        }
        "Write" => (ChangeKind::Created, vec![all_new(text("content")?)]),
        "Edit" => {
            let mut hunks = describe::hunks(text("old_string")?, text("new_string")?);
            // These lines are counted from the start of the excerpt, not of the file.
            hunks.iter_mut().for_each(|hunk| hunk.start = None);
            (ChangeKind::Edited, hunks)
        }
        _ => return None,
    };
    Some(FileChange {
        path: path.into(),
        kind,
        hunks,
    })
}

fn all_new(content: &str) -> Hunk {
    Hunk {
        start: None,
        lines: content
            .lines()
            .map(|line| Line::Added(line.into()))
            .collect(),
    }
}

/// The result of the tools that write files.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    file_path: String,
    structured_patch: Vec<Patch>,
    /// `None` if there was no such file.
    original_file: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Patch {
    old_start: u32,
    new_start: u32,
    /// Each begins with a space, a plus or a minus.
    lines: Vec<String>,
}

/// What a call has changed, as far as its result says so.
pub fn done(result: &Value) -> Option<FileChange> {
    let Written {
        file_path,
        structured_patch,
        original_file,
    } = Written::deserialize(result).ok()?;
    // A new file comes without a patch, and then the plan says it all.
    original_file?;
    let line = |line: String| {
        let (sign, text) = line.split_at_checked(1)?;
        match sign {
            " " => Some(Line::Same(text.into())),
            "+" => Some(Line::Added(text.into())),
            "-" => Some(Line::Removed(text.into())),
            _ => None,
        }
    };
    let hunk = |patch: Patch| Hunk {
        start: Some((patch.old_start, patch.new_start)),
        lines: patch.lines.into_iter().filter_map(line).collect(),
    };
    Some(FileChange {
        path: file_path,
        kind: ChangeKind::Edited,
        hunks: structured_patch.into_iter().map(hunk).collect(),
    })
}

pub fn end(is_error: bool, meta: Option<&ResultMeta>) -> ToolEnd {
    let decision = meta.and_then(|meta| meta.permission_decision.as_ref());
    let ended = meta.and_then(|meta| meta.call_ended.as_deref());
    if ended == Some("stopped_during_run") {
        ToolEnd::Canceled
    } else if decision.is_some_and(|decision| decision.decision == "reject") {
        ToolEnd::Denied
    } else if is_error {
        ToolEnd::Failed
    } else {
        ToolEnd::Succeeded
    }
}

/// What a tool gave back, for the user to read. Pictures are left out.
pub fn output(call: &ToolCall, end: ToolEnd, content: &Value, result: &Value) -> String {
    match (end, content) {
        // All there is then is an instruction to the model.
        (ToolEnd::Denied | ToolEnd::Canceled, _) => String::new(),
        (ToolEnd::Succeeded, _) if !call.changes.is_empty() => String::new(),
        // The content has tags around it that are meant for the model.
        (ToolEnd::Failed, _) if result.is_string() => result.as_str().unwrap_or_default().into(),
        // Of a command the model is even told that it printed nothing.
        _ if result["stdout"].is_string() => {
            let streams =
                ["stdout", "stderr"].map(|name| result[name].as_str().unwrap_or_default());
            streams.join("\n").trim_matches('\n').into()
        }
        (_, Value::Array(blocks)) => {
            let texts: Vec<_> = blocks.iter().filter_map(|it| it["text"].as_str()).collect();
            texts.join("\n")
        }
        _ => content.as_str().unwrap_or_default().into(),
    }
}

#[derive(Deserialize)]
struct Questions {
    questions: Vec<Question>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Question {
    question: String,
    #[serde(default)]
    options: Vec<Choice>,
    #[serde(default)]
    multi_select: bool,
}

#[derive(Deserialize)]
struct Choice {
    label: String,
    description: Option<String>,
}

pub fn questions(input: &Value) -> Vec<Decision> {
    let questions = Questions::deserialize(input).map_or(Vec::new(), |input| input.questions);
    let answer = |choice: Choice| mia_domain::Answer {
        text: choice.label,
        detail: choice.description,
        recommended: false,
    };
    questions
        .into_iter()
        .map(|question| Decision {
            question: question.question,
            answers: question.options.into_iter().map(answer).collect(),
            several: question.multi_select,
        })
        .collect()
}

/// The input of [`ASK_USER`] with the user's answers in it.
pub fn answered(mut input: Value, answers: &[Vec<String>]) -> Value {
    let questions = questions(&input);
    input["answers"] = questions
        .into_iter()
        .zip(answers)
        .map(|(question, answers)| (question.question, answers.join(", ").into()))
        .collect::<serde_json::Map<_, _>>()
        .into();
    input
}
