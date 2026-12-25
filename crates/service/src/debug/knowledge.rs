//! What mia knows, for whoever debugs it, in as many characters as they want to read.

use mia_domain::{Limits, Workbench};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// The parts of the settings that hold nothing secret. The others may, because users write keys
/// into places that are not meant for them, so only their names are told.
const PLAIN: [&str; 2] = ["window", Limits::NAME];

/// Everything that mia knows. A field that is new there has to be thought about here.
pub fn all(workbench: &Workbench) -> Value {
    let Workbench {
        projects,
        bots,
        sessions,
        items,
        chains,
        messages,
        posts,
        automations,
        missions,
        proposals,
        settings,
    } = workbench;
    let settings: Map<_, _> = settings
        .iter()
        .map(|(name, value)| match PLAIN.contains(&&**name) {
            true => (name.clone(), value.clone()),
            false => (name.clone(), "not told, because it may hold secrets".into()),
        })
        .collect();
    json!({
        "projects": by_id(projects),
        "bots": by_id(bots),
        "sessions": by_id(sessions),
        "items": by_id(items),
        "chains": by_id(chains.iter()),
        "messages": by_id(messages.iter()),
        "posts": by_id(posts.iter()),
        "automations": by_id(automations),
        "missions": by_id(missions),
        "proposals": by_id(proposals),
        "settings": settings,
    })
}

/// Each of them under its own id, so that it stays where it is while others come and go.
fn by_id<T: Serialize>(things: impl IntoIterator<Item = T>) -> Value {
    let things = things.into_iter().map(|thing| {
        let thing = json!(thing);
        let id = match &thing["id"] {
            Value::String(id) => id.clone(),
            id => id.to_string(),
        };
        (id, thing)
    });
    Value::Object(things.collect())
}

/// The part of a value that a JSON pointer leads to.
pub fn part<'a>(value: &'a Value, pointer: &str) -> Result<&'a Value, String> {
    if let Some(part) = value.pointer(pointer) {
        return Ok(part);
    }
    if !pointer.starts_with('/') {
        return Err("`at` begins with a slash, as in `/sessions`".into());
    }
    let above = pointer.rsplit_once('/').map_or("", |(above, _)| above);
    let above_it = part(value, above)?;
    let names = match above_it {
        Value::Object(fields) => fields.keys().cloned().collect::<Vec<_>>().join(", "),
        Value::Array(entries) => format!("{} entries, counted from 0", entries.len()),
        _ => "nothing".into(),
    };
    Err(format!(
        "there is nothing at `{pointer}`. `{above}` has {names}"
    ))
}

/// As much of a value as fits into about so many characters. Where something is left out, it says
/// how much that is.
pub fn shorten(value: &Value, room: usize) -> Value {
    let length = length(value);
    if length <= room {
        return value.clone();
    }
    match value {
        Value::String(text) => {
            let start: String = text.chars().take(room).collect();
            format!("{start}… and {} more characters", length - room).into()
        }
        Value::Array(entries) if room / entries.len() >= LEAST => {
            let share = share(entries.iter(), room);
            entries.iter().map(|it| shorten(it, share)).collect()
        }
        Value::Object(fields) if room / fields.len() >= LEAST => {
            let share = share(fields.values(), room);
            let shorten = |(name, it): (&String, &Value)| (name.clone(), shorten(it, share));
            Value::Object(fields.iter().map(shorten).collect())
        }
        Value::Array(entries) => format!("{} entries, {length} characters", entries.len()).into(),
        Value::Object(_) => format!("{length} characters").into(),
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
    }
}

/// With less room than this for each part nothing sensible can be said about them.
const LEAST: usize = 24;

/// How much room each of the large ones has once the small ones have what they need.
fn share<'a>(parts: impl ExactSizeIterator<Item = &'a Value>, room: usize) -> usize {
    let count = parts.len();
    let equal = room / count;
    let small = parts.map(length).filter(|length| *length <= equal);
    let (small, taken) = small.fold((0, 0), |(small, taken), it| (small + 1, taken + it));
    (room - taken) / (count - small).max(1)
}

pub fn length(value: &Value) -> usize {
    value.to_string().chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_room_stays_and_the_rest_says_how_much_it_is() {
        let long = "x".repeat(1000);
        let known = json!({
            "id": 7,
            "title": "Fix the parser",
            "text": long,
            "events": vec!["something that was said"; 500],
        });
        assert_eq!(shorten(&known, 100_000), known);

        let short = shorten(&known, 300);
        assert_eq!(
            (&short["id"], &short["title"]),
            (&json!(7), &known["title"])
        );
        let text = short["text"].as_str().unwrap();
        assert!(
            text.starts_with("xxxxx") && text.ends_with(" more characters"),
            "{text}"
        );
        assert_eq!(short["events"], "500 entries, 13001 characters");
        assert!(length(&short) < 400, "{short}");
    }

    #[test]
    fn whoever_goes_astray_is_told_what_there_is() {
        let known = json!({"sessions": {"a1": {"title": "One"}, "b2": {"title": "Two"}}});
        assert_eq!(part(&known, ""), Ok(&known));
        assert_eq!(part(&known, "/sessions/b2/title"), Ok(&json!("Two")));
        let refusal = part(&known, "/sessions/c3").unwrap_err();
        assert_eq!(
            refusal,
            "there is nothing at `/sessions/c3`. `/sessions` has a1, b2"
        );
        assert!(part(&known, "sessions").unwrap_err().contains("slash"));
    }

    #[test]
    fn of_settings_that_may_hold_secrets_only_the_name_is_told() {
        let mut workbench = Workbench::default();
        let agents = json!({"claude": {"environment": {"KEY": {"Text": "sk-QZQZ"}}}});
        workbench.settings.insert("agents".into(), agents);
        let window = json!({"language": "English"});
        workbench.settings.insert("window".into(), window.clone());
        let known = all(&workbench);
        assert_eq!(known["settings"]["window"], window);
        assert!(known["settings"].get("agents").is_some());
        assert!(!known.to_string().contains("QZQZ"));
    }
}
