use std::collections::BTreeMap;

use mia_domain::{ModelSpec, OptionError, OptionKind, OptionSpec, OptionValue};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::CallError;

/// Stands for the value in the [`request`](ModelOption::request) of an option.
pub const VALUE: &str = "{value}";

/// A model mia can ask, as the provider's list describes it or the user has entered it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    /// The provider's own name for it, which goes into every request.
    pub id: String,
    /// What the user sees.
    pub name: String,
    pub context_window: Option<u64>,
    pub output_limit: Option<u64>,
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default)]
    pub options: Vec<ModelOption>,
}

/// What a model can do. `None` when nobody has said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capabilities {
    pub images: Option<bool>,
    pub tools: Option<bool>,
    pub reasoning: Option<bool>,
}

/// An option of a model that mia asks itself: the description all options share, and the way the
/// value gets into the request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelOption {
    /// Its default is sent when nothing is chosen. Without one the provider decides.
    #[serde(flatten)]
    pub spec: OptionSpec,
    /// A piece of JSON that is merged into the request, with [`VALUE`] where the value goes:
    /// `{"reasoning": {"effort": "{value}"}}`. A `null` removes what mia would send there.
    ///
    /// The piece of a switch may do without [`VALUE`]. It is then sent when the switch is on, and
    /// nothing is when it is off.
    pub request: Value,
}

impl Model {
    /// A model of which only the id is known.
    pub fn new(id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            name: id.clone(),
            id,
            context_window: None,
            output_limit: None,
            capabilities: Capabilities::default(),
            options: Vec::new(),
        }
    }

    /// The model in the form that agents describe theirs, for the control they share.
    pub fn spec(&self) -> ModelSpec {
        let options = self.options.iter().map(|option| option.spec.clone());
        ModelSpec {
            id: self.id.clone(),
            name: self.name.clone(),
            context_window: self.context_window,
            output_limit: self.output_limit,
            options: Some(options.collect()),
        }
    }

    /// Everything about the options that cannot work.
    pub fn problems(&self) -> Vec<CallError> {
        let check = |option: &ModelOption| match &option.spec.default {
            Some(default) => option.piece(default).err(),
            None => option.check().err(),
        };
        self.options.iter().filter_map(check).collect()
    }

    /// The pieces that the chosen values, and the defaults of all other options, add to a request.
    pub(crate) fn pieces(
        &self,
        chosen: &BTreeMap<String, OptionValue>,
    ) -> Result<Vec<Piece<'_>>, CallError> {
        let known = |id: &String| self.options.iter().any(|option| option.spec.id == *id);
        if let Some(id) = chosen.keys().find(|id| !known(id)) {
            return Err(invalid(id, OptionError::NoSuchOption));
        }
        let mut pieces = Vec::new();
        for option in &self.options {
            let id = &option.spec.id;
            if let Some(value) = chosen.get(id).or(option.spec.default.as_ref())
                && let Some(json) = option.piece(value)?
            {
                pieces.push(Piece { option: id, json });
            }
        }
        Ok(pieces)
    }
}

/// What an option adds to a request.
pub(crate) struct Piece<'a> {
    pub option: &'a str,
    pub json: Value,
}

impl Piece<'_> {
    /// Whether it sets the field with this path. Providers write the names of their fields in
    /// more than one way: `thinking_level` is `thinkingLevel`.
    pub fn sets(&self, path: &str) -> bool {
        fn plain(name: &str) -> String {
            name.replace('_', "").to_lowercase()
        }
        fn has(piece: &Value, mut path: std::str::Split<'_, char>) -> bool {
            match (piece, path.next()) {
                (Value::Object(fields), Some(name)) => fields
                    .iter()
                    .any(|(field, inner)| plain(field) == plain(name) && has(inner, path.clone())),
                _ => true,
            }
        }
        has(&self.json, path.split('.'))
    }
}

impl ModelOption {
    /// The piece of the request with the value in its place, or `None` if nothing is to be sent.
    pub fn piece(&self, value: &OptionValue) -> Result<Option<Value>, CallError> {
        self.check()?;
        self.spec
            .check(value)
            .map_err(|error| invalid(&self.spec.id, error))?;
        let off = *value == OptionValue::Switch(false) && !mentions_value(&self.request);
        Ok((!off).then(|| fill(&self.request, value)))
    }

    fn check(&self) -> Result<(), CallError> {
        let has_place = mentions_value(&self.request) || self.spec.kind == OptionKind::Switch;
        if self.request.is_object() && has_place {
            Ok(())
        } else {
            Err(CallError::Undeliverable(self.spec.id.clone()))
        }
    }
}

fn invalid(option: &str, error: OptionError) -> CallError {
    CallError::InvalidOption {
        option: option.into(),
        error,
    }
}

fn mentions_value(piece: &Value) -> bool {
    match piece {
        Value::String(text) => text.contains(VALUE),
        Value::Array(items) => items.iter().any(mentions_value),
        Value::Object(fields) => fields.values().any(mentions_value),
        _ => false,
    }
}

fn fill(piece: &Value, value: &OptionValue) -> Value {
    match piece {
        Value::String(text) if text == VALUE => plain_json(value),
        Value::String(text) => match plain_json(value) {
            Value::String(value) => text.replace(VALUE, &value),
            other => text.replace(VALUE, &other.to_string()),
        }
        .into(),
        Value::Array(items) => items.iter().map(|item| fill(item, value)).collect(),
        Value::Object(fields) => {
            let fields = fields.iter();
            let filled = fields.map(|(name, piece)| (name.clone(), fill(piece, value)));
            Value::Object(filled.collect())
        }
        other => other.clone(),
    }
}

/// The value as JSON. Whole numbers have no decimal point, which most APIs insist on.
fn plain_json(value: &OptionValue) -> Value {
    match value {
        OptionValue::Switch(on) => json!(on),
        OptionValue::Number(number) if number.fract() == 0.0 => json!(*number as i64),
        OptionValue::Number(number) => json!(number),
        OptionValue::Text(text) => json!(text),
    }
}

/// Merges a piece into a request as JSON Merge Patch does: objects are merged, anything else is
/// replaced, and `null` removes.
pub(crate) fn merge(request: &mut Value, piece: Value) {
    let Value::Object(piece) = piece else {
        *request = piece;
        return;
    };
    if !request.is_object() {
        *request = Value::Object(Map::new());
    }
    for (name, piece) in piece {
        if piece.is_null() {
            request.as_object_mut().and_then(|all| all.remove(&name));
        } else {
            merge(&mut request[&name], piece);
        }
    }
}
