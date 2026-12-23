//! How tools and their work are put into words that any agent's user can read.

use mia_domain::{Hunk, Line};
use serde_json::Value;
use similar::{ChangeTag, TextDiff};

/// How many unchanged lines are shown around a change.
const CONTEXT: usize = 3;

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

/// The name of a tool. Those of MCP servers are called `mcp__<server>__<tool>`.
pub fn tool_name(name: &str) -> String {
    let parts = name
        .strip_prefix("mcp__")
        .and_then(|name| name.split_once("__"));
    parts.map_or_else(|| name.into(), |(server, tool)| format!("{server}: {tool}"))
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

/// What differs between two versions of a text.
pub fn hunks(before: &str, after: &str) -> Vec<Hunk> {
    let diff = TextDiff::from_lines(before, after);
    let groups = diff.grouped_ops(CONTEXT);
    let hunk = |group: &Vec<similar::DiffOp>| {
        let first = group.first()?;
        let line = |change: similar::Change<&str>| {
            let text = change.value().trim_end_matches(['\n', '\r']).to_owned();
            match change.tag() {
                ChangeTag::Equal => Line::Same(text),
                ChangeTag::Insert => Line::Added(text),
                ChangeTag::Delete => Line::Removed(text),
            }
        };
        let number = |index: usize| u32::try_from(index + 1).unwrap_or(u32::MAX);
        Some(Hunk {
            start: Some((
                number(first.old_range().start),
                number(first.new_range().start),
            )),
            lines: group
                .iter()
                .flat_map(|op| diff.iter_changes(op))
                .map(line)
                .collect(),
        })
    };
    groups.iter().filter_map(hunk).collect()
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

    #[test]
    fn hunks_show_a_change_with_the_lines_around_it() {
        let before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let after = "1\n2\n3\n4\nfive\n6\n7\n8\n9";
        let same = |text: &str| Line::Same(text.into());
        assert_eq!(
            hunks(before, after),
            [Hunk {
                start: Some((2, 2)),
                lines: vec![
                    same("2"),
                    same("3"),
                    same("4"),
                    Line::Removed("5".into()),
                    Line::Added("five".into()),
                    same("6"),
                    same("7"),
                    same("8"),
                    Line::Removed("9".into()),
                    Line::Added("9".into()),
                ],
            }]
        );
        assert_eq!(hunks("same\n", "same\n"), []);
    }
}
