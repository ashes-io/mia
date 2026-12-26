//! OpenCode's tools, file changes and exit statuses in Mia's domain language.

use std::{
    fs,
    path::{Path, PathBuf},
};

use mia_domain::{ChangeKind, FileChange, Hunk, Step, ToolCall, ToolEnd, ToolKind};
use serde_json::Value;

use crate::describe;

/// Tools whose work is shown as a decision inquiry or step list rather than a tool card.
pub fn is_hidden(name: &str) -> bool {
    matches!(name, "question" | "todowrite" | "todoread")
}

/// Steps declared through `todowrite`.
pub fn steps(name: &str, input: &Value) -> Option<Vec<Step>> {
    if name != "todowrite" {
        return None;
    }
    describe::steps(&input["todos"], "content")
        .or_else(|| describe::steps(&input["todos"], "text"))
        .or_else(|| describe::steps(&input["todos"], "step"))
}

/// What a file looked like before an edit or write ran.
#[derive(Clone)]
pub struct Snapshot {
    pub raw_path: String,
    pub resolved: PathBuf,
    pub before: Option<String>,
}

pub fn call(
    id: String,
    name: &str,
    input: &Value,
    folder: &Path,
    mcp_servers: &[String],
) -> (ToolCall, Option<Snapshot>) {
    let (kind, title) = classify(name, input, mcp_servers);
    let snapshot = snapshot_for(name, input, folder);
    let changes = planned_changes(name, input, snapshot.as_ref());
    let call = ToolCall {
        id,
        kind,
        title,
        input: describe::input(input),
        changes,
    };
    (call, snapshot)
}

/// Synthesizes a `ToolCall` when a permission prompt arrives for an action without a running call.
pub fn fallback_call(
    id: String,
    action: &str,
    resources: &[String],
    mcp_servers: &[String],
) -> ToolCall {
    let resource = resources.first().map_or(action, String::as_str);
    let (kind, title) = match action {
        "shell" | "bash" => (ToolKind::Run, resource.into()),
        "edit" | "external_directory" => (ToolKind::Edit, resource.into()),
        "read" | "list" => (ToolKind::Read, resource.into()),
        "glob" | "grep" | "codesearch" => (ToolKind::Search, resource.into()),
        "webfetch" | "websearch" => (ToolKind::Fetch, resource.into()),
        other => classify(other, &Value::Null, mcp_servers),
    };
    ToolCall {
        id,
        kind,
        title,
        input: resources.join("\n"),
        changes: Vec::new(),
    }
}

fn classify(name: &str, input: &Value, mcp_servers: &[String]) -> (ToolKind, String) {
    let field = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| input[*key].as_str().filter(|s| !s.is_empty()))
            .unwrap_or(name)
            .to_owned()
    };
    match name {
        "shell" | "bash" => (ToolKind::Run, field(&["command"])),
        "write" | "edit" | "multiedit" => (ToolKind::Edit, field(&["path", "filePath"])),
        "patch" | "apply_patch" => (ToolKind::Edit, name.into()),
        "read" | "list" | "ls" => (ToolKind::Read, field(&["path", "filePath"])),
        "glob" | "grep" | "codesearch" => (ToolKind::Search, field(&["pattern", "query"])),
        "webfetch" | "websearch" => (ToolKind::Fetch, field(&["url", "query"])),
        _ => {
            if let Some(tool) = name.strip_prefix("mia_") {
                return describe::server_tool(describe::MIA, tool);
            }
            for server in mcp_servers {
                if let Some(rest) = name.strip_prefix(server.as_str())
                    && let Some(tool) = rest.strip_prefix('_')
                {
                    return describe::server_tool(server, tool);
                }
            }
            describe::tool(name)
        }
    }
}

fn snapshot_for(name: &str, input: &Value, folder: &Path) -> Option<Snapshot> {
    if !matches!(name, "write" | "edit" | "multiedit") {
        return None;
    }
    let raw_path = input["path"]
        .as_str()
        .or_else(|| input["filePath"].as_str())?
        .to_owned();
    let resolved = folder.join(&raw_path);
    let before = fs::read_to_string(&resolved).ok();
    Some(Snapshot {
        raw_path,
        resolved,
        before,
    })
}

fn planned_changes(name: &str, input: &Value, snapshot: Option<&Snapshot>) -> Vec<FileChange> {
    let Some(snapshot) = snapshot else {
        return Vec::new();
    };
    match name {
        "write" => {
            let Some(content) = input["content"].as_str() else {
                return Vec::new();
            };
            let (kind, hunks) = match &snapshot.before {
                None => (ChangeKind::Created, vec![describe::all_new(content)]),
                Some(before) => (ChangeKind::Edited, Hunk::between(before, content)),
            };
            vec![FileChange {
                path: snapshot.raw_path.clone(),
                kind,
                hunks,
            }]
        }
        "edit" => {
            let (Some(old), Some(new)) = (input["oldString"].as_str(), input["newString"].as_str())
            else {
                return Vec::new();
            };
            let (kind, hunks) = match &snapshot.before {
                Some(before) => {
                    let after = if input["replaceAll"].as_bool() == Some(true) {
                        before.replace(old, new)
                    } else {
                        before.replacen(old, new, 1)
                    };
                    (ChangeKind::Edited, Hunk::between(before, &after))
                }
                None => (
                    ChangeKind::Edited,
                    Hunk::between(old, new)
                        .into_iter()
                        .map(|hunk| Hunk {
                            start: None,
                            ..hunk
                        })
                        .collect(),
                ),
            };
            vec![FileChange {
                path: snapshot.raw_path.clone(),
                kind,
                hunks,
            }]
        }
        _ => Vec::new(),
    }
}

/// Completes a tool call from `session.tool.success`, inspecting disk snapshots and exit codes.
pub fn finish_success(
    call: &mut ToolCall,
    snapshot: Option<Snapshot>,
    content: &Value,
    metadata: &Value,
) -> (ToolEnd, String) {
    let text = extract_output(content);
    if let Some(snapshot) = snapshot {
        let after = fs::read_to_string(&snapshot.resolved).ok();
        let created = text.starts_with("Created file")
            || metadata["files"][0]["status"]
                .as_str()
                .is_some_and(|status| matches!(status, "added" | "created"));
        let before = if created {
            None
        } else if let (Some(after_str), Some(patch)) =
            (after.as_deref(), metadata["files"][0]["patch"].as_str())
        {
            reverse_patch(after_str, patch).or(snapshot.before)
        } else {
            snapshot.before
        };
        let change = match (before, after) {
            (None, Some(after)) => Some(FileChange {
                path: snapshot.raw_path,
                kind: ChangeKind::Created,
                hunks: vec![describe::all_new(&after)],
            }),
            (Some(before), Some(after)) => Some(FileChange {
                path: snapshot.raw_path,
                kind: ChangeKind::Edited,
                hunks: Hunk::between(&before, &after),
            }),
            (Some(before), None) => Some(FileChange {
                path: snapshot.raw_path,
                kind: ChangeKind::Deleted,
                hunks: Hunk::between(&before, ""),
            }),
            (None, None) => None,
        };
        if let Some(change) = change {
            call.changes = vec![change];
        }
    } else if call.changes.is_empty()
        && let Some(files) = metadata["files"].as_array()
    {
        call.changes = files
            .iter()
            .filter_map(|file| {
                let path = file["file"].as_str()?.to_owned();
                let patch = file["patch"].as_str().unwrap_or_default();
                let kind = match file["status"].as_str() {
                    Some("added" | "created") => ChangeKind::Created,
                    Some("deleted" | "removed") => ChangeKind::Deleted,
                    _ => ChangeKind::Edited,
                };
                Some(FileChange {
                    path,
                    kind,
                    hunks: describe::patch(patch),
                })
            })
            .collect();
    }

    let exit_failed = metadata["exit"].as_i64().is_some_and(|code| code != 0);
    let end = if exit_failed {
        ToolEnd::Failed
    } else {
        ToolEnd::Succeeded
    };
    if end == ToolEnd::Succeeded && !call.changes.is_empty() {
        return (end, String::new());
    }
    (end, text)
}

/// Reconstructs the pre-edit file text from the post-edit file text and OpenCode's unified diff
/// so `Hunk::between` produces exact 3-context-line hunks even when the disk write completed
/// before `session.tool.called` arrived over SSE.
fn reverse_patch(after: &str, patch: &str) -> Option<String> {
    let after_lines: Vec<&str> = after.lines().collect();
    let mut before_lines: Vec<&str> = Vec::with_capacity(after_lines.len());
    let mut before_trailing_nl = after.ends_with('\n');
    let mut cursor = 0usize;
    let mut lines = patch.lines().peekable();
    let mut saw_hunk = false;

    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("@@ ") else {
            continue;
        };
        saw_hunk = true;
        let header = rest.split(" @@").next()?;
        let plus = header
            .split_whitespace()
            .find_map(|part| part.strip_prefix('+'))?;
        let (new_start, new_count) = match plus.split_once(',') {
            Some((start, count)) => (start.parse::<usize>().ok()?, count.parse::<usize>().ok()?),
            None => (plus.parse::<usize>().ok()?, 1usize),
        };
        let target = if new_count == 0 {
            new_start
        } else {
            new_start.checked_sub(1)?
        };
        if target < cursor || target > after_lines.len() {
            return None;
        }
        before_lines.extend_from_slice(&after_lines[cursor..target]);
        cursor = target;

        let mut last_sign = ' ';
        while let Some(&next) = lines.peek() {
            if next.starts_with("@@ ") || next.starts_with("Index: ") || next.starts_with("--- ") {
                break;
            }
            let entry = lines.next()?;
            if let Some(ctx) = entry.strip_prefix(' ') {
                if cursor >= after_lines.len() {
                    return None;
                }
                before_lines.push(ctx);
                cursor += 1;
                last_sign = ' ';
            } else if let Some(removed) = entry.strip_prefix('-') {
                before_lines.push(removed);
                last_sign = '-';
            } else if entry.starts_with('+') {
                if cursor >= after_lines.len() {
                    return None;
                }
                cursor += 1;
                last_sign = '+';
            } else if entry.starts_with('\\') {
                if cursor == after_lines.len() {
                    match last_sign {
                        '-' => before_trailing_nl = false,
                        '+' => before_trailing_nl = true,
                        _ => {}
                    }
                }
            } else {
                break;
            }
        }
    }

    if !saw_hunk || cursor > after_lines.len() {
        return None;
    }
    before_lines.extend_from_slice(&after_lines[cursor..]);
    let mut out = before_lines.join("\n");
    if !before_lines.is_empty() && before_trailing_nl {
        out.push('\n');
    }
    Some(out)
}

pub fn extract_output(content: &Value) -> String {
    let texts: Vec<&str> = match content {
        Value::Array(items) => items.iter().filter_map(|it| it["text"].as_str()).collect(),
        Value::String(text) => vec![text.as_str()],
        _ => Vec::new(),
    };
    texts.join("\n").replace("\r\n", "\n").trim_end().to_owned()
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

#[cfg(test)]
mod tests {
    use mia_domain::Line;
    use serde_json::json;

    use super::*;

    #[test]
    fn an_edit_whose_file_was_written_before_the_call_event_still_shows_its_hunks() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("numbers.txt");
        let after = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        fs::write(&file, after).unwrap();

        let input = json!({
            "path": file.to_str().unwrap(),
            "oldString": "five",
            "newString": "5",
        });
        let (mut call, snapshot) = call("c1".into(), "edit", &input, dir.path(), &[]);
        let metadata = json!({
            "files": [{
                "file": "numbers.txt",
                "patch": "Index: numbers.txt\n===================================================================\n--- numbers.txt\n+++ numbers.txt\n@@ -1,9 +1,9 @@\n 1\n 2\n 3\n 4\n-five\n+5\n 6\n 7\n 8\n 9\n",
                "status": "modified",
                "additions": 1,
                "deletions": 1,
            }]
        });
        let (end, output) = finish_success(&mut call, snapshot, &json!([]), &metadata);
        assert_eq!((end, output.as_str()), (ToolEnd::Succeeded, ""));
        assert_eq!(call.changes.len(), 1);
        assert_eq!(call.changes[0].kind, ChangeKind::Edited);
        assert_eq!(
            call.changes[0].hunks,
            vec![Hunk {
                start: Some((2, 2)),
                lines: vec![
                    Line::Same("2".into()),
                    Line::Same("3".into()),
                    Line::Same("4".into()),
                    Line::Removed("five".into()),
                    Line::Added("5".into()),
                    Line::Same("6".into()),
                    Line::Same("7".into()),
                    Line::Same("8".into()),
                ],
            }]
        );
    }

    #[test]
    fn a_new_file_written_before_the_call_event_is_still_marked_created() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("new.txt");
        let after = "hello\nworld\n";
        fs::write(&file, after).unwrap();

        let input = json!({
            "path": file.to_str().unwrap(),
            "content": after,
        });
        let (mut call, snapshot) = call("c2".into(), "write", &input, dir.path(), &[]);
        let content = json!([{"type": "text", "text": "Created file successfully: new.txt"}]);
        let (end, output) = finish_success(&mut call, snapshot, &content, &json!({}));
        assert_eq!((end, output.as_str()), (ToolEnd::Succeeded, ""));
        assert_eq!(
            call.changes,
            vec![FileChange {
                path: file.to_str().unwrap().into(),
                kind: ChangeKind::Created,
                hunks: vec![describe::all_new(after)],
            }]
        );
    }
}
