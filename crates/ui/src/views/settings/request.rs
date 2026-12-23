use gpui_kit::{component::StyledExt as _, *};
use mia_models::Request;
use serde_json::Value;

use crate::{ActivePalette as _, TextSize as _};

/// A line of JSON, and whether it is there because of the option in question.
#[derive(Debug, PartialEq)]
struct Line {
    text: String,
    marked: bool,
}

/// A request as it goes out, with what `piece` has added to it marked.
pub fn request_view(
    request: &Request,
    piece: Option<&Value>,
    cx: &App,
) -> impl IntoElement + use<> {
    let p = cx.palette();
    let mut lines = Vec::new();
    write(&request.body, piece, 0, String::new(), "", &mut lines);
    let spoken: Vec<_> = lines.iter().map(|line| &*line.text).collect();
    div()
        .id("request")
        .role(Role::Label)
        .aria_label(spoken.join("\n"))
        .test_support()
        .v_flex()
        .w_full()
        .py(px(8.))
        .rounded(px(6.))
        .bg(p.canvas)
        .overflow_x_scroll()
        .code()
        .child(
            div()
                .px(px(12.))
                .pb(px(4.))
                .text_color(p.faint)
                .child(format!("POST {}", request.url)),
        )
        .children(lines.into_iter().map(|line| {
            let row = div()
                .flex_none()
                .min_w_full()
                .px(px(12.))
                .whitespace_nowrap();
            let row = match line.marked {
                true => row.bg(p.jade_tint).text_color(p.jade),
                false => row.text_color(p.soft),
            };
            row.child(line.text)
        }))
}

fn write(
    value: &Value,
    piece: Option<&Value>,
    depth: usize,
    before: String,
    after: &str,
    lines: &mut Vec<Line>,
) {
    let marked = piece.is_some_and(|piece| covers(piece, value));
    let mut line = |text: String| {
        let text = format!("{}{text}", "  ".repeat(depth));
        lines.push(Line { text, marked });
    };
    // Each entry: what stands before it, the entry, and what the piece has at the same place.
    type Entry<'a> = (String, &'a Value, Option<&'a Value>);
    let (open, entries, close): (_, Vec<Entry>, _) = match value {
        Value::Object(fields) if !fields.is_empty() => {
            let entries = fields.iter().map(|(name, value)| {
                let within = match piece {
                    Some(Value::Object(piece)) => piece.get(name),
                    piece => piece,
                };
                (format!("{}: ", Value::from(name.as_str())), value, within)
            });
            ("{", entries.collect(), "}")
        }
        Value::Array(items) if !items.is_empty() => {
            // A piece replaces a list as a whole.
            let within = piece.filter(|_| marked);
            (
                "[",
                items
                    .iter()
                    .map(|item| (String::new(), item, within))
                    .collect(),
                "]",
            )
        }
        plain => return line(format!("{before}{plain}{after}")),
    };
    line(format!("{before}{open}"));
    let last = entries.len() - 1;
    for (nth, (before, value, within)) in entries.into_iter().enumerate() {
        let after = if nth < last { "," } else { "" };
        write(value, within, depth + 1, before, after, lines);
    }
    lines.push(Line {
        text: format!("{}{close}{after}", "  ".repeat(depth)),
        marked,
    });
}

/// Whether all of `value` comes from `piece`.
fn covers(piece: &Value, value: &Value) -> bool {
    match (piece, value) {
        (Value::Object(piece), Value::Object(fields)) => fields
            .iter()
            .all(|(name, value)| piece.get(name).is_some_and(|piece| covers(piece, value))),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Line, write};

    /// The lines, with a bar before those that are marked.
    fn lines(body: Value, piece: Value) -> Vec<String> {
        let mut lines = Vec::new();
        write(&body, Some(&piece), 0, String::new(), "", &mut lines);
        let mark = |line: Line| format!("{}{}", if line.marked { "|" } else { " " }, line.text);
        lines.into_iter().map(mark).collect()
    }

    #[test]
    fn what_a_piece_has_added_is_marked_down_to_the_last_field() {
        let body = json!({
            "model": "m-1",
            "reasoning": {"effort": "high"},
            "text": {"format": "plain", "verbosity": "low"},
            "stop": ["a", {"b": 1}],
        });
        let piece = json!({
            "reasoning": {"effort": "high"}, "text": {"verbosity": "low"}, "stop": ["a", {"b": 1}],
        });
        assert_eq!(
            lines(body, piece),
            [
                " {",
                "   \"model\": \"m-1\",",
                "|  \"reasoning\": {",
                "|    \"effort\": \"high\"",
                "|  },",
                "   \"text\": {",
                "     \"format\": \"plain\",",
                "|    \"verbosity\": \"low\"",
                "   },",
                "|  \"stop\": [",
                "|    \"a\",",
                "|    {",
                "|      \"b\": 1",
                "|    }",
                "|  ]",
                " }",
            ]
        );
    }
}
