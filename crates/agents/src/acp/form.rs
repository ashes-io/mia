//! Forms with which an agent asks the user something.

use mia_domain::{Answer, Decision};
use serde_json::{Map, Value, json};

pub struct Form {
    /// What the agent needs to know, and why.
    pub message: String,
    pub fields: Vec<Field>,
}

pub struct Field {
    pub name: String,
    /// What to fill in, if the agent has words for it.
    pub title: Option<String>,
    /// The field for an answer in the user's own words, if this one only takes its choices.
    pub own_words: Option<String>,
    kind: Kind,
    /// What the agent suggests.
    default: Value,
}

enum Kind {
    Text,
    Number,
    Switch,
    One(Vec<Choice>),
    Several(Vec<Choice>),
}

struct Choice {
    value: String,
    title: String,
    description: Option<String>,
}

const YES: &str = "Yes";
const NO: &str = "No";

impl Form {
    pub fn read(params: &Value) -> Self {
        let properties = params["requestedSchema"]["properties"].as_object();
        let fields = properties.into_iter().flatten();
        Self {
            message: text(&params["message"]).unwrap_or_default(),
            fields: fields.filter_map(|(name, it)| field(name, it)).collect(),
        }
    }

    /// One for each field.
    pub fn decisions(&self) -> Vec<Decision> {
        let mut message = Some(self.message.clone()).filter(|message| !message.is_empty());
        let decision = |field: &Field| Decision {
            question: match (message.take(), field.title.clone()) {
                (Some(message), Some(title)) => format!("{message}\n\n{title}"),
                (Some(words), None) | (None, Some(words)) => words,
                (None, None) => field.name.clone(),
            },
            answers: field.answers(),
            several: matches!(field.kind, Kind::Several(_)),
            changes_of: None,
        };
        self.fields.iter().map(decision).collect()
    }

    /// The form as the user has filled it in. An answer that a field does not take is left out.
    pub fn content(&self, answers: &[Vec<String>]) -> Map<String, Value> {
        let mut content = Map::new();
        for (field, answers) in self.fields.iter().zip(answers) {
            if let Some(value) = field.value(answers) {
                content.insert(field.name.clone(), value);
            } else if let Some(name) = field.own_words.clone()
                && !answers.is_empty()
            {
                content.insert(name, json!(answers.join(", ")));
            }
        }
        content
    }
}

impl Field {
    fn answers(&self) -> Vec<Answer> {
        let answer = |text: String, detail, recommended| Answer {
            text,
            detail,
            recommended,
        };
        match &self.kind {
            Kind::Text | Kind::Number => {
                let suggested = match &self.default {
                    Value::Null => None,
                    Value::String(text) => Some(text.clone()),
                    other => Some(other.to_string()),
                };
                suggested
                    .into_iter()
                    .map(|text| answer(text, None, true))
                    .collect()
            }
            Kind::Switch => [(YES, true), (NO, false)]
                .map(|(text, value)| answer(text.into(), None, self.default == value))
                .into(),
            Kind::One(choices) | Kind::Several(choices) => choices
                .iter()
                .map(|choice| {
                    let is_default = match &self.default {
                        Value::Array(values) => values.contains(&json!(choice.value)),
                        value => *value == choice.value,
                    };
                    answer(choice.title.clone(), choice.description.clone(), is_default)
                })
                .collect(),
        }
    }

    /// `None` if the field does not take this.
    fn value(&self, answers: &[String]) -> Option<Value> {
        let first = answers.first()?;
        let choose = |choices: &[Choice], answer: &String| {
            let chosen = choices.iter().find(|choice| choice.title == *answer);
            chosen.map(|choice| choice.value.clone())
        };
        match &self.kind {
            Kind::Text => Some(json!(answers.join(", "))),
            Kind::Number => serde_json::from_str(first).ok().filter(Value::is_number),
            Kind::Switch => match &**first {
                YES => Some(json!(true)),
                NO => Some(json!(false)),
                _ => None,
            },
            Kind::One(choices) => choose(choices, first).map(Value::from),
            Kind::Several(choices) => {
                let chosen = answers.iter().map(|answer| choose(choices, answer));
                chosen.collect::<Option<Vec<_>>>().map(Value::from)
            }
        }
    }
}

/// `None` if a later version of the protocol has added this kind of field.
fn field(name: &str, property: &Value) -> Option<Field> {
    let kind = match property["type"].as_str()? {
        "string" => choices(property).map_or(Kind::Text, Kind::One),
        "number" | "integer" => Kind::Number,
        "boolean" => Kind::Switch,
        "array" => Kind::Several(choices(&property["items"])?),
        _ => return None,
    };
    Some(Field {
        name: name.into(),
        title: text(&property["title"]).or_else(|| text(&property["description"])),
        own_words: None,
        kind,
        default: property["default"].clone(),
    })
}

fn choices(schema: &Value) -> Option<Vec<Choice>> {
    if let Some(values) = schema["enum"].as_array() {
        let choice = |value: String| Choice {
            title: value.clone(),
            value,
            description: None,
        };
        return Some(values.iter().filter_map(text).map(choice).collect());
    }
    let titled = ["oneOf", "anyOf"].map(|name| schema[name].as_array());
    let choice = |it: &Value| {
        let value = text(&it["const"])?;
        Some(Choice {
            title: text(&it["title"]).unwrap_or_else(|| value.clone()),
            value,
            description: text(&it["description"]),
        })
    };
    let titled = titled.into_iter().flatten().next()?;
    Some(titled.iter().filter_map(choice).collect())
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(Into::into)
}
