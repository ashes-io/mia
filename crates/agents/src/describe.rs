//! How tools and their work are put into words that any agent's user can read.

use mia_domain::{Hunk, Line, Step, StepState, ToolKind};
use serde_json::Value;

/// The input of a tool, one named value after the other.
pub fn input(input: &Value) -> String {
    let Value::Object(fields) = input else {
        return value(input);
    };
    let line = |(name, field): (&String, &Value)| {
        let text = value(field);
        let gap = if text.contains('\n') { "\n" } else { " " };
        format!("{name}:{gap}{text}")
    };
    fields.iter().map(line).collect::<Vec<_>>().join("\n")
}

fn value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(_) | Value::Object(_) => format!("{value:#}"),
        _ => value.to_string(),
    }
}

/// The name by which agents know the server of mia's tools.
pub const MIA: &str = "mia";

/// A tool that the adapter knows only by its name. Those of MCP servers are called
/// `mcp__<server>__<tool>`.
pub fn tool(name: &str) -> (ToolKind, String) {
    let parts = name
        .strip_prefix("mcp__")
        .and_then(|name| name.split_once("__"));
    match parts {
        Some((server, tool)) => server_tool(server, tool),
        None => (ToolKind::Other, name.into()),
    }
}

/// A tool of an MCP server.
pub fn server_tool(server: &str, tool: &str) -> (ToolKind, String) {
    let kind = match server {
        MIA => ToolKind::Mia,
        _ => ToolKind::Other,
    };
    (kind, format!("{server}: {tool}"))
}

/// The steps that an agent has listed, each with a status and its words in the field `text`.
/// `None` if that is no such list.
pub fn steps(list: &Value, text: &str) -> Option<Vec<Step>> {
    let step = |step: &Value| {
        Some(Step {
            text: step[text].as_str()?.into(),
            state: step_state(&step["status"])?,
        })
    };
    list.as_array()?.iter().map(step).collect()
}

/// The status of a step, for which all agents have the same words.
pub fn step_state(status: &Value) -> Option<StepState> {
    match status.as_str()? {
        "pending" => Some(StepState::Ahead),
        "in_progress" | "inProgress" => Some(StepState::Now),
        "completed" => Some(StepState::Done),
        _ => None,
    }
}

/// The lines of a file that is written as a whole.
pub fn all_new(content: &str) -> Hunk {
    Hunk {
        start: None,
        lines: content
            .lines()
            .map(|line| Line::Added(line.into()))
            .collect(),
    }
}

/// The hunks of a unified diff of one file.
pub fn patch(diff: &str) -> Vec<Hunk> {
    let mut hunks = Vec::<Hunk>::new();
    for line in diff.lines() {
        if let Some(ranges) = line.strip_prefix("@@ ") {
            let mut starts = ranges.split(' ').map(|range| {
                let start = range.trim_start_matches(['-', '+']).split(',').next()?;
                start.parse().ok()
            });
            hunks.push(Hunk {
                start: starts.next().flatten().zip(starts.next().flatten()),
                lines: Vec::new(),
            });
        } else if let Some(hunk) = hunks.last_mut() {
            hunk.lines.extend(diff_line(line));
        }
    }
    hunks
}

/// A line of a diff, which begins with a space, a plus or a minus.
pub fn diff_line(line: &str) -> Option<Line> {
    let (sign, text) = line.split_at_checked(1)?;
    match sign {
        " " => Some(Line::Same(text.into())),
        "+" => Some(Line::Added(text.into())),
        "-" => Some(Line::Removed(text.into())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn input_reads_as_a_list_of_named_values() {
        let given = json!({"to": "Reviewer", "text": "One\nTwo", "urgent": true, "tags": ["a"]});
        assert_eq!(
            input(&given),
            "to: Reviewer\ntext:\nOne\nTwo\nurgent: true\ntags:\n[\n  \"a\"\n]"
        );
        assert_eq!(input(&json!({})), "");
        assert_eq!(input(&json!("ls")), "ls");
    }

    #[test]
    fn a_patch_is_read_with_its_line_numbers() {
        let diff = "--- a.txt\n+++ a.txt\n@@ -2,3 +2,2 @@ fn main() {\n two\n-three\n-- four\n+3\n\
                    @@ -9 +8 @@\n-nine\n+9\n\\ No newline at end of file\n";
        let removed = |text: &str| Line::Removed(text.into());
        let added = |text: &str| Line::Added(text.into());
        let expected = [
            Hunk {
                start: Some((2, 2)),
                lines: vec![
                    Line::Same("two".into()),
                    removed("three"),
                    removed("- four"),
                    added("3"),
                ],
            },
            Hunk {
                start: Some((9, 8)),
                lines: vec![removed("nine"), added("9")],
            },
        ];
        assert_eq!(patch(diff), expected);
    }
}
