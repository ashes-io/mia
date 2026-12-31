use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::SessionId;

/// How often an agent may give a result that does not have the form that the script asks for.
const TRIES: u32 = 3;

/// How far the script has come that leads a mission. Nobody keeps it running: whenever there is a
/// new result, mia runs it again from the top, with all results so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    /// The names of the phases that have begun.
    pub phases: Vec<String>,
    /// What the script tells the user on the way.
    pub log: Vec<ScriptLine>,
    /// All that it has asked of agents.
    // shortcut: each change saves all of this again, which is fine for the few hundred turns of a
    // mission; give each call a record of its own when missions grow beyond that.
    pub calls: Vec<ScriptCall>,
    /// How many results it had when it ran last. `None` if it has to run whatever there is.
    ran_with: Option<usize>,
    /// Why it cannot go on.
    pub error: Option<ScriptError>,
    /// What it has printed. It is there once the script is through.
    pub output: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptLine {
    pub phase: Option<String>,
    pub text: String,
}

/// A workflow script kept on disk to be run again, in a project or for all projects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptWorkflow {
    pub name: String,
    pub description: Option<String>,
    pub script: String,
    pub is_project: bool,
}

/// Something that a script wants from an agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptCall {
    /// Which call of the script it is. This stays the same however often the script runs.
    pub place: String,
    /// Where in the text of the script it stands.
    #[serde(default)]
    pub position: Option<ScriptPosition>,
    pub phase: Option<String>,
    pub job: ScriptJob,
    /// Whoever does it. `None` as long as it waits for its turn.
    pub member: Option<SessionId>,
    pub state: CallState,
    /// How many results did not have the right form.
    misses: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptJob {
    pub prompt: String,
    /// The name of the duty, as the script says it.
    pub duty: String,
    /// The JSON Schema of the result.
    pub schema: Map<String, Value>,
    /// Calls with the same name are for the same agent, one after the other.
    pub name: Option<String>,
    /// Which entry of the team is to do it, in the words that stand there.
    pub entry: Option<String>,
}

impl ScriptJob {
    /// What it goes by: its name, or else how it begins.
    pub fn title(&self) -> &str {
        self.name.as_deref().unwrap_or_else(|| self.beginning())
    }

    /// The first line of what is asked.
    pub fn beginning(&self) -> &str {
        self.prompt.trim().lines().next().unwrap_or_default().trim()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CallState {
    /// Nobody has given a result yet.
    Open,
    /// The result is there, but the changes that belong to it are not on the branch of the mission.
    Unjoined(Value),
    /// The script can go on with the result, or with why there is none.
    Over(Result<Value, String>),
}

/// Why the script of a mission cannot go on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub struct ScriptError {
    pub position: Option<ScriptPosition>,
    pub fault: ScriptFault,
}

/// Where something is in a script. Both numbers begin with 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptPosition {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum ScriptFault {
    /// The script is wrong. The interpreter says how, in English.
    #[error("{0}")]
    Wrong(String),
    /// The call at this place has failed, and the script has nothing else to go on with.
    #[error("an agent has failed: {why}")]
    AgentFailed { place: String, why: String },
    /// The script depends on something that is not the same every time.
    #[error("it has asked for something else at this place before")]
    Changed,
    #[error("`{0}` has another duty or entry in an earlier call")]
    TwoWithOneName(String),
    #[error("there is no duty `{0}`")]
    NoSuchDuty(String),
    #[error("the team has no entry `{0}` for this duty")]
    NoSuchEntry(String),
    #[error("it asks for more than {0} agents")]
    TooManyAgents(usize),
    #[error("it has taken more than {0} steps")]
    TooManySteps(u64),
    #[error("it has taken more than {0} seconds")]
    TooLong(u64),
    /// Whatever ran the script or was to end the mission has failed. It says how, in English.
    #[error("{0}")]
    Broken(String),
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.position {
            Some(ScriptPosition { line, column }) => {
                write!(f, "line {line}, column {column}: {}", self.fault)
            }
            None => self.fault.fmt(f),
        }
    }
}

impl ScriptCall {
    pub fn new(place: String, phase: Option<String>, job: ScriptJob) -> Self {
        Self {
            place,
            position: None,
            phase,
            job,
            member: None,
            state: CallState::Open,
            misses: 0,
        }
    }

    pub fn at(mut self, position: Option<ScriptPosition>) -> Self {
        self.position = position;
        self
    }

    pub fn is_over(&self) -> bool {
        matches!(self.state, CallState::Over(_))
    }

    /// A result did not have the right form. Tells whether the agent may try once more.
    pub fn miss(&mut self) -> bool {
        self.misses += 1;
        self.misses < TRIES
    }
}

impl Workflow {
    /// The call that a member is at.
    pub fn call_of(&mut self, member: SessionId) -> Option<&mut ScriptCall> {
        let mut calls = self.calls.iter_mut();
        calls.find(|call| call.member == Some(member) && !call.is_over())
    }

    /// The calls whose turn it is, by their places in the list, each with whoever has done the one
    /// before it under the same name.
    pub fn next_calls(&self) -> Vec<(usize, Option<SessionId>)> {
        let calls = self.calls.iter().enumerate();
        let waiting = calls.filter(|(_, call)| call.member.is_none() && !call.is_over());
        let next = waiting.filter_map(|(nth, call)| {
            let name = call.job.name.as_ref();
            let mut before = self.calls[..nth].iter().rev();
            match before.find(|it| name.is_some() && it.job.name.as_ref() == name) {
                Some(before) if before.is_over() => Some((nth, before.member)),
                Some(_) => None,
                None => Some((nth, None)),
            }
        });
        next.collect()
    }

    /// How many results the script would have if it ran now.
    pub fn results(&self) -> usize {
        self.calls.iter().filter(|call| call.is_over()).count()
    }

    /// Whether there is anything new for the script.
    pub fn is_due(&self) -> bool {
        self.error.is_none() && self.ran_with != Some(self.results())
    }

    /// The script has run with so many `results` and waits for more.
    pub fn has_run(&mut self, results: usize) {
        self.ran_with = Some(results);
    }

    /// The user wants it to go on after an error. If an agent has failed, another gets the job.
    pub fn retry(&mut self) {
        if let Some(error) = self.error.take() {
            self.ran_with = None;
            if let ScriptFault::AgentFailed { place, .. } = error.fault {
                self.calls.retain(|call| call.place != place);
            }
        }
    }
}

/// How far into nested schemas and values coercion walks before leaving deeper nodes alone.
const COERCE_DEPTH: usize = 64;

/// Coerces common model output quirks—omitted optional properties sent as `null` when `null` is not
/// an allowed type, and JSON-encoded strings sent where structured or typed non-string values are
/// expected—against a JSON Schema.
pub fn coerce_to_schema(schema: &Value, value: Value) -> Value {
    coerce_node(schema, schema, value, COERCE_DEPTH)
}

fn coerce_node(root: &Value, schema: &Value, value: Value, depth: usize) -> Value {
    if depth == 0 {
        return value;
    }
    let schema = deref_schema(root, schema);
    match value {
        Value::String(raw) => {
            if !schema_allows_kind(root, schema, "string", 16)
                && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
                && !parsed.is_string()
                && schema_allows_value(root, schema, &parsed, 16)
            {
                return coerce_node(root, schema, parsed, depth - 1);
            }
            Value::String(raw)
        }
        Value::Object(mut map) => {
            let Some(schema_obj) = schema.as_object() else {
                return Value::Object(map);
            };
            let props = schema_obj.get("properties").and_then(Value::as_object);
            let required = schema_obj.get("required").and_then(Value::as_array);
            let is_required =
                |key: &str| required.is_some_and(|req| req.iter().any(|r| r.as_str() == Some(key)));
            if let Some(props) = props {
                map.retain(|key, val| {
                    if !val.is_null() || is_required(key) {
                        return true;
                    }
                    match props.get(key) {
                        Some(prop_schema) => schema_allows_kind(root, prop_schema, "null", 16),
                        None => true,
                    }
                });
            }
            let additional = schema_obj
                .get("additionalProperties")
                .filter(|it| it.is_object());
            let map = map
                .into_iter()
                .map(|(key, val)| {
                    let sub = props.and_then(|p| p.get(&key)).or(additional);
                    let val = match sub {
                        Some(sub) => coerce_node(root, sub, val, depth - 1),
                        None => val,
                    };
                    (key, val)
                })
                .collect();
            Value::Object(map)
        }
        Value::Array(items) => {
            let item_schema = schema
                .as_object()
                .and_then(|obj| obj.get("items"))
                .filter(|it| it.is_object());
            match item_schema {
                Some(sub) => Value::Array(
                    items
                        .into_iter()
                        .map(|item| coerce_node(root, sub, item, depth - 1))
                        .collect(),
                ),
                None => Value::Array(items),
            }
        }
        other => other,
    }
}

fn deref_schema<'a>(root: &'a Value, mut schema: &'a Value) -> &'a Value {
    for _ in 0..16 {
        let Some(target) = schema
            .as_object()
            .and_then(|obj| obj.get("$ref"))
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix('#'))
            .and_then(|ptr| root.pointer(ptr))
        else {
            break;
        };
        schema = target;
    }
    schema
}

fn schema_allows_value(root: &Value, schema: &Value, value: &Value, depth: usize) -> bool {
    match value {
        Value::Null => schema_allows_kind(root, schema, "null", depth),
        Value::Bool(_) => schema_allows_kind(root, schema, "boolean", depth),
        Value::Number(n) if n.is_i64() || n.is_u64() => {
            schema_allows_kind(root, schema, "integer", depth)
                || schema_allows_kind(root, schema, "number", depth)
        }
        Value::Number(_) => schema_allows_kind(root, schema, "number", depth),
        Value::String(_) => schema_allows_kind(root, schema, "string", depth),
        Value::Array(_) => schema_allows_kind(root, schema, "array", depth),
        Value::Object(_) => schema_allows_kind(root, schema, "object", depth),
    }
}

fn value_matches_kind(value: &Value, kind: &str) -> bool {
    match kind {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "integer" => value.as_number().is_some_and(|n| n.is_i64() || n.is_u64()),
        "number" => value.is_number(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => false,
    }
}

fn schema_allows_kind(root: &Value, schema: &Value, kind: &str, depth: usize) -> bool {
    if depth == 0 {
        return true;
    }
    match schema {
        Value::Bool(allowed) => *allowed,
        Value::Object(map) => {
            if let Some(target) = map
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix('#'))
                .and_then(|ptr| root.pointer(ptr))
                && !schema_allows_kind(root, target, kind, depth - 1)
            {
                return false;
            }
            if let Some(declared) = map.get("type") {
                let matches_one = |t: &str| t == kind || (kind == "integer" && t == "number");
                let ok = match declared {
                    Value::String(t) => matches_one(t),
                    Value::Array(ts) => ts.iter().filter_map(Value::as_str).any(matches_one),
                    _ => true,
                };
                if !ok {
                    return false;
                }
            }
            if let Some(Value::Array(items)) = map.get("enum")
                && !items.iter().any(|item| value_matches_kind(item, kind))
            {
                return false;
            }
            if let Some(constant) = map.get("const")
                && !value_matches_kind(constant, kind)
            {
                return false;
            }
            for keyword in ["anyOf", "oneOf"] {
                if let Some(Value::Array(branches)) = map.get(keyword)
                    && !branches
                        .iter()
                        .any(|b| schema_allows_kind(root, b, kind, depth - 1))
                {
                    return false;
                }
            }
            if let Some(Value::Array(branches)) = map.get("allOf")
                && !branches
                    .iter()
                    .all(|b| schema_allows_kind(root, b, kind, depth - 1))
            {
                return false;
            }
            true
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::*;

    fn call(place: &str, name: Option<&str>) -> ScriptCall {
        let job = ScriptJob {
            prompt: "Look.".into(),
            duty: "review".into(),
            schema: Map::new(),
            name: name.map(Into::into),
            entry: None,
        };
        ScriptCall::new(place.into(), None, job)
    }

    fn done(why: Result<(), &str>) -> CallState {
        CallState::Over(why.map(|()| Value::Null).map_err(Into::into))
    }

    #[test]
    fn calls_with_the_same_name_have_their_turns_one_after_the_other() {
        let mut workflow = Workflow {
            calls: vec![
                call("1", Some("Eva")),
                call("2", None),
                call("3", Some("Eva")),
                call("4", Some("Eva")),
            ],
            ..Workflow::default()
        };
        assert_eq!(workflow.next_calls(), [(0, None), (1, None)]);
        let eva = SessionId::from(Uuid::from_u128(1));
        workflow.calls[0].member = Some(eva);
        assert_eq!(workflow.next_calls(), [(1, None)]);
        workflow.calls[0].state = CallState::Unjoined(Value::Null);
        assert_eq!(workflow.next_calls(), [(1, None)]);
        workflow.calls[0].state = done(Ok(()));
        assert_eq!(workflow.next_calls(), [(1, None), (2, Some(eva))]);
    }

    #[test]
    fn a_script_runs_again_for_every_new_result_and_when_the_user_wants_it_to() {
        let mut workflow = Workflow::default();
        assert!(workflow.is_due());
        workflow.calls = vec![call("1", None), call("2", None)];
        workflow.has_run(0);
        assert!(!workflow.is_due());
        workflow.calls[0].state = done(Err("no tokens left"));
        workflow.calls[1].state = CallState::Unjoined(Value::Null);
        assert!(workflow.is_due());

        let fault = ScriptFault::AgentFailed {
            place: "1".into(),
            why: "no tokens left".into(),
        };
        workflow.has_run(1);
        let position = ScriptPosition { line: 3, column: 5 };
        let error = ScriptError {
            position: Some(position),
            fault,
        };
        let words = "line 3, column 5: an agent has failed: no tokens left";
        assert_eq!(error.to_string(), words);
        workflow.error = Some(error);
        assert!(!workflow.is_due());
        workflow.retry();
        assert!(workflow.is_due());
        assert_eq!(
            workflow.calls,
            [ScriptCall {
                state: CallState::Unjoined(Value::Null),
                ..call("2", None)
            }]
        );
    }

    #[test]
    fn coerce_to_schema_strips_disallowed_optional_nulls_and_parses_stringified_json_values() {
        let schema = json!({
            "$defs": {
                "step": {
                    "type": "object",
                    "properties": {
                        "title": {"type": "string"},
                        "line": {"type": "integer"},
                        "note": {"type": ["string", "null"]},
                    },
                    "required": ["title"],
                }
            },
            "type": "object",
            "properties": {
                "lines": {"type": "integer"},
                "ok": {"type": "boolean"},
                "files": {"type": "array", "items": {"type": "string"}},
                "steps": {"type": "array", "items": {"$ref": "#/$defs/step"}},
                "summary": {"type": ["string", "null"]},
                "raw": {"type": "string"},
            },
            "required": ["lines", "raw"],
        });

        let given = json!({
            "lines": "258",
            "ok": null,
            "files": "[\"src/lib.rs\", \"src/main.rs\"]",
            "steps": "[{\"title\": \"Check\", \"line\": null, \"note\": null}]",
            "summary": null,
            "raw": "{\"kept_as_string\": true}",
            "unknown_null": null,
        });

        assert_eq!(
            coerce_to_schema(&schema, given),
            json!({
                "lines": 258,
                "files": ["src/lib.rs", "src/main.rs"],
                "steps": [{"title": "Check", "note": null}],
                "summary": null,
                "raw": "{\"kept_as_string\": true}",
                "unknown_null": null,
            })
        );

        // Required nulls are never stripped, and top-level stringified objects are parsed and coerced.
        let stringified =
            json!("{\"lines\": null, \"ok\": \"true\", \"files\": null, \"raw\": \"hi\"}");
        assert_eq!(
            coerce_to_schema(&schema, stringified),
            json!({
                "lines": null,
                "ok": true,
                "raw": "hi",
            })
        );
    }
}
