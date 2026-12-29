//! What can be chosen in a session, and the choices that the agent does not know yet.

use std::collections::VecDeque;

use mia_domain::{Choice, ModelSpec, OptionKind, OptionSpec, OptionValue, Selection};
use serde_json::{Value, json};

use super::wire::{ConfigKind, ConfigOption, Offer, OfferedValue, known};

/// The options of one session. The agent decides which there are, and that can depend on the
/// model.
pub struct Options {
    current: Vec<ConfigOption>,
    /// As they were in the beginning. That is what applies when nothing is chosen.
    initial: Vec<ConfigOption>,
    /// What is to be changed, in this order. `None` goes back to the beginning.
    planned: VecDeque<(String, Option<OptionValue>)>,
}

impl Options {
    /// `list` is what the agent says about the session.
    pub fn new(list: &Value) -> Self {
        let current: Vec<ConfigOption> = known(list);
        Self {
            initial: current.clone(),
            current,
            planned: VecDeque::new(),
        }
    }

    /// The agent has said how the options are now.
    pub fn update(&mut self, list: &Value) {
        if list.is_array() {
            self.current = known(list);
        }
    }

    pub fn set(&mut self, id: &str, value: &str) {
        let value = OptionValue::Text(value.into());
        self.planned.push_back((id.into(), Some(value)));
    }

    /// Goes from one choice to another.
    pub fn choose(&mut self, old: &Selection, new: &Selection) {
        if old == new {
            return;
        }
        // The other options can depend on the model.
        self.choose_model(new.model.clone());
        let dropped = old
            .options
            .keys()
            .filter(|id| !new.options.contains_key(*id));
        self.planned.extend(dropped.map(|id| (id.clone(), None)));
        let chosen = new.options.iter();
        self.planned
            .extend(chosen.map(|(id, value)| (id.clone(), Some(value.clone()))));
    }

    pub fn choose_model(&mut self, model: Option<String>) {
        if let Some(option) = self.model_option() {
            let id = option.id.clone();
            self.planned.push_back((id, model.map(OptionValue::Text)));
        }
    }

    /// The next change that the agent has to be told, as the protocol wants it. Its answer has to
    /// go to [`update`](Self::update) before the one after it is asked for.
    pub fn next_change(&mut self) -> Option<Value> {
        while let Some((id, chosen)) = self.planned.pop_front() {
            let Some(option) = find(&self.current, &id) else {
                continue;
            };
            let initial = || {
                let initial = find(&self.initial, &id)?.current();
                option.offers(&initial).then_some(initial)
            };
            let value = chosen.or_else(initial);
            if let Some(value) = value.filter(|value| *value != option.current()) {
                let mut change = json!({"configId": id, "value": value});
                if let ConfigKind::Boolean { .. } = option.kind {
                    change["type"] = json!("boolean");
                }
                return Some(change);
            }
        }
        None
    }

    /// The model that answers. Empty if the agent does not say.
    pub fn model(&self) -> String {
        match self.model_option().map(ConfigOption::current) {
            Some(OptionValue::Text(model)) => model,
            _ => String::new(),
        }
    }

    /// All known models, the present one first when it is among them. They have no options yet.
    pub fn models(&self) -> Vec<ModelSpec> {
        let current = self.model();
        let values = self.model_option().map(ConfigOption::values);
        let entries = values.unwrap_or_default().into_iter().map(|offered| {
            crate::catalog::CatalogEntry::new(ModelSpec {
                id: offered.value.clone(),
                name: offered.name.clone(),
                context_window: None,
                output_limit: None,
                options: None,
            })
        });
        let mut models = crate::catalog::normalize_models(entries, None, &[]);
        models.sort_by_key(|model| model.id != current);
        models
    }

    /// The options of the present model, except for the one of this name.
    pub fn specs(&self, hidden: Option<&str>) -> Vec<OptionSpec> {
        let model = self.model_option().map(|option| &*option.id);
        let options = self.current.iter();
        options
            .filter(|option| ![model, hidden].contains(&Some(&*option.id)))
            .map(ConfigOption::spec)
            .filter(crate::catalog::keeps_option)
            .collect()
    }

    fn model_option(&self) -> Option<&ConfigOption> {
        let mut options = self.current.iter();
        options.find(|option| option.category.as_deref() == Some("model"))
    }
}

fn find<'a>(options: &'a [ConfigOption], id: &str) -> Option<&'a ConfigOption> {
    options.iter().find(|option| option.id == id)
}

impl ConfigOption {
    fn current(&self) -> OptionValue {
        match &self.kind {
            ConfigKind::Select { current_value, .. } => OptionValue::Text(current_value.clone()),
            ConfigKind::Boolean { current_value } => OptionValue::Switch(*current_value),
        }
    }

    /// The values of a list, whether it has groups or not.
    fn values(&self) -> Vec<&OfferedValue> {
        let ConfigKind::Select { options, .. } = &self.kind else {
            return Vec::new();
        };
        let values = options.iter().flat_map(|offer| match offer {
            Offer::Group { options } => options.iter().collect(),
            Offer::Single(value) => vec![value],
        });
        values.collect()
    }

    fn spec(&self) -> OptionSpec {
        let choice = |offered: &OfferedValue| Choice {
            value: offered.value.clone(),
            label: offered.name.clone(),
        };
        OptionSpec {
            id: self.id.clone(),
            label: self.name.clone(),
            kind: match self.kind {
                ConfigKind::Select { .. } => {
                    OptionKind::Choice(self.values().into_iter().map(choice).collect())
                }
                ConfigKind::Boolean { .. } => OptionKind::Switch,
            },
            default: Some(self.current()),
            sets_effort: self.category.as_deref() == Some("thought_level"),
        }
    }

    fn offers(&self, value: &OptionValue) -> bool {
        self.spec().check(value).is_ok()
    }
}
