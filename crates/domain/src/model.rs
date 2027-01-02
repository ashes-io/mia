use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A model an agent or a provider offers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub id: String,
    pub name: String,
    pub context_window: Option<u64>,
    pub output_limit: Option<u64>,
    /// `None` when nobody has said which options the model takes.
    pub options: Option<Vec<OptionSpec>>,
}

/// One setting a model accepts. The same description draws the control and checks the value,
/// whoever offers the model. How a value is passed on is known where the model is called.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptionSpec {
    pub id: String,
    pub label: String,
    pub kind: OptionKind,
    /// What applies when nothing is chosen, where that is known.
    pub default: Option<OptionValue>,
    /// It says how hard the model thinks. The values of a choice then go from the least to the
    /// most.
    #[serde(default)]
    pub sets_effort: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OptionKind {
    Choice(Vec<Choice>),
    Switch,
    Number { min: f64, max: f64, step: f64 },
    Text,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionValue {
    Switch(bool),
    Number(f64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, thiserror::Error)]
pub enum OptionError {
    #[error("the model has no such option")]
    NoSuchOption,
    #[error("the value has the wrong type")]
    WrongType,
    #[error("the value is not one of the choices")]
    NotAChoice,
    #[error("the value is not between {min} and {max}")]
    OutOfRange { min: f64, max: f64 },
    #[error("the value is not a multiple of {step} above {min}")]
    OffStep { min: f64, step: f64 },
}

impl OptionSpec {
    pub fn check(&self, value: &OptionValue) -> Result<(), OptionError> {
        match (&self.kind, value) {
            (OptionKind::Choice(choices), OptionValue::Text(value)) => choices
                .iter()
                .any(|choice| choice.value == *value)
                .then_some(())
                .ok_or(OptionError::NotAChoice),
            (OptionKind::Switch, OptionValue::Switch(_))
            | (OptionKind::Text, OptionValue::Text(_)) => Ok(()),
            (&OptionKind::Number { min, max, step }, OptionValue::Number(value)) => {
                if !(min..=max).contains(value) {
                    return Err(OptionError::OutOfRange { min, max });
                }
                // Decimal steps such as 0.1 have no exact binary form.
                let steps = (value - min) / step;
                if step > 0.0 && (steps - steps.round()).abs() > 1e-6 {
                    return Err(OptionError::OffStep { min, step });
                }
                Ok(())
            }
            _ => Err(OptionError::WrongType),
        }
    }
}

/// What was chosen. Anything left out is up to the agent or provider.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Selection {
    pub model: Option<String>,
    pub options: BTreeMap<String, OptionValue>,
}

impl Selection {
    /// What is chosen, by the names that the agent gives it where they are known. Where the choice
    /// is left to the agent, the model `in_use` is what it has chosen.
    pub fn names(&self, in_use: Option<&String>, models: &[ModelSpec]) -> Vec<String> {
        let id = self.model.as_ref().or(in_use);
        let model = models.iter().find(|model| Some(&model.id) == id);
        let name = model.map_or(id, |model| Some(&model.name));
        let specs = model.and_then(|model| model.options.as_deref());
        let specs = specs.unwrap_or_default();
        let options = self.options.iter().filter_map(|(id, value)| {
            let spec = specs.iter().find(|spec| spec.id == *id);
            match (value, spec.map(|spec| (&spec.label, &spec.kind))) {
                (OptionValue::Text(value), Some((_, OptionKind::Choice(choices)))) => {
                    let choice = choices.iter().find(|choice| choice.value == *value);
                    Some(choice.map_or(value, |choice| &choice.label))
                }
                (OptionValue::Text(value), _) => Some(value),
                (OptionValue::Switch(true), Some((label, _))) => Some(label),
                // The rest says nothing without its name, and is seldom changed.
                _ => None,
            }
        });
        name.into_iter().chain(options).cloned().collect()
    }

    /// These choices, completed by those of a less specific `base`.
    pub fn over(self, base: &Selection) -> Selection {
        let mut options = base.options.clone();
        options.extend(self.options);
        Selection {
            model: self.model.or_else(|| base.model.clone()),
            options,
        }
    }

    /// Everything about the choice that `model` does not accept.
    pub fn problems(&self, model: &ModelSpec) -> Vec<(String, OptionError)> {
        let Some(specs) = &model.options else {
            return Vec::new();
        };
        let check = |(id, value): (&String, &OptionValue)| {
            let spec = specs.iter().find(|spec| spec.id == *id);
            let error = spec
                .map_or(Err(OptionError::NoSuchOption), |spec| spec.check(value))
                .err()?;
            Some((id.clone(), error))
        };
        self.options.iter().filter_map(check).collect()
    }

    /// The same with another of these `models`, or with none, without the options that it does not
    /// take.
    pub fn with_model(&self, model: Option<String>, models: &[ModelSpec]) -> Self {
        let taken = options_of(models, model.as_deref());
        let mut options = self.options.clone();
        options.retain(|id, value| {
            let spec = taken.iter().find(|spec| spec.id == *id);
            spec.is_some_and(|spec| spec.check(value).is_ok())
        });
        Self { model, options }
    }

    /// Drops the options that `model` does not accept.
    pub fn fit(&mut self, model: &ModelSpec) {
        for (id, _) in self.problems(model) {
            self.options.remove(&id);
        }
    }
}

/// The options of a model, or without one those that all models take whose options are known.
pub fn options_of<'a>(models: &'a [ModelSpec], chosen: Option<&str>) -> Vec<&'a OptionSpec> {
    let mut known = models
        .iter()
        .filter(|model| chosen.is_none_or(|chosen| model.id == chosen))
        .filter_map(|model| model.options.as_deref());
    let first = known.next().unwrap_or_default();
    let others: Vec<_> = known.collect();
    let is_shared = |spec: &&OptionSpec| others.iter().all(|specs| specs.contains(spec));
    first.iter().filter(is_shared).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> OptionValue {
        OptionValue::Text(value.into())
    }

    fn effort(levels: &[&str]) -> OptionSpec {
        let choice = |level: &&str| Choice {
            value: level.to_string(),
            label: level.to_string(),
        };
        OptionSpec {
            id: "effort".into(),
            label: "Effort".into(),
            kind: OptionKind::Choice(levels.iter().map(choice).collect()),
            default: None,
            sets_effort: true,
        }
    }

    fn budget() -> OptionSpec {
        OptionSpec {
            id: "budget".into(),
            label: "Thinking budget".into(),
            kind: OptionKind::Number {
                min: 1024.0,
                max: 32768.0,
                step: 1024.0,
            },
            default: None,
            sets_effort: true,
        }
    }

    fn model(options: Option<Vec<OptionSpec>>) -> ModelSpec {
        ModelSpec {
            id: "m".into(),
            name: "M".into(),
            context_window: None,
            output_limit: None,
            options,
        }
    }

    fn selection(model: Option<&str>, options: &[(&str, OptionValue)]) -> Selection {
        Selection {
            model: model.map(Into::into),
            options: options
                .iter()
                .map(|(id, value)| (id.to_string(), value.clone()))
                .collect(),
        }
    }

    #[test]
    fn each_kind_of_option_accepts_only_its_own_values() {
        use OptionValue::*;
        let switch = OptionSpec {
            kind: OptionKind::Switch,
            ..budget()
        };
        let free = OptionSpec {
            kind: OptionKind::Text,
            ..budget()
        };
        let range = OptionError::OutOfRange {
            min: 1024.0,
            max: 32768.0,
        };
        let cases = [
            (effort(&["low", "high"]), text("high"), Ok(())),
            (
                effort(&["low", "high"]),
                text("max"),
                Err(OptionError::NotAChoice),
            ),
            (
                effort(&["low", "high"]),
                Number(1.0),
                Err(OptionError::WrongType),
            ),
            (switch.clone(), Switch(true), Ok(())),
            (switch, text("true"), Err(OptionError::WrongType)),
            (budget(), Number(1024.0), Ok(())),
            (budget(), Number(32768.0), Ok(())),
            (budget(), Number(1023.0), Err(range.clone())),
            (budget(), Number(f64::NAN), Err(range)),
            (
                budget(),
                Number(1500.0),
                Err(OptionError::OffStep {
                    min: 1024.0,
                    step: 1024.0,
                }),
            ),
            (free, text("anything"), Ok(())),
        ];
        for (option, value, expected) in cases {
            assert_eq!(
                option.check(&value),
                expected,
                "{:?} with {value:?}",
                option.kind
            );
        }
    }

    #[test]
    fn decimal_steps_are_not_upset_by_rounding() {
        let kind = OptionKind::Number {
            min: 0.0,
            max: 2.0,
            step: 0.1,
        };
        let temperature = OptionSpec { kind, ..budget() };
        for tenths in 0..=20 {
            let value = OptionValue::Number(f64::from(tenths) / 10.0);
            assert_eq!(temperature.check(&value), Ok(()), "{value:?}");
        }
    }

    #[test]
    fn a_more_specific_choice_wins_and_the_rest_shows_through() {
        let bot = selection(
            Some("m"),
            &[("effort", text("low")), ("fast", OptionValue::Switch(true))],
        );
        let run = selection(None, &[("effort", text("high"))]);
        assert_eq!(
            run.over(&bot),
            selection(
                Some("m"),
                &[
                    ("effort", text("high")),
                    ("fast", OptionValue::Switch(true))
                ]
            )
        );
    }

    #[test]
    fn a_choice_fits_a_new_model_by_losing_what_it_does_not_accept() {
        let mut chosen = selection(
            Some("m"),
            &[
                ("effort", text("max")),
                ("budget", OptionValue::Number(2048.0)),
            ],
        );
        let new = model(Some(vec![effort(&["low", "high"]), budget()]));
        assert_eq!(
            chosen.problems(&new),
            [("effort".to_string(), OptionError::NotAChoice)]
        );
        chosen.fit(&new);
        assert_eq!(
            chosen,
            selection(Some("m"), &[("budget", OptionValue::Number(2048.0))])
        );
    }

    #[test]
    fn options_are_dropped_for_a_model_without_any_but_kept_when_nothing_is_known() {
        let chosen = selection(Some("m"), &[("effort", text("high"))]);

        let mut none = chosen.clone();
        none.fit(&model(Some(vec![])));
        assert!(none.options.is_empty());

        let mut unknown = chosen.clone();
        unknown.fit(&model(None));
        assert_eq!(unknown, chosen);
        assert_eq!(chosen.problems(&model(None)), []);
    }

    #[test]
    fn values_are_written_as_plain_json() {
        let chosen = selection(
            None,
            &[
                ("a", text("high")),
                ("b", OptionValue::Number(2048.0)),
                ("c", OptionValue::Switch(false)),
            ],
        );
        let json = serde_json::to_string(&chosen.options).unwrap();
        assert_eq!(json, r#"{"a":"high","b":2048.0,"c":false}"#);
        assert_eq!(
            serde_json::from_str::<BTreeMap<_, _>>(&json).unwrap(),
            chosen.options
        );
    }

    #[test]
    fn another_model_gets_only_the_options_that_it_takes() {
        let named = |id: &str, options| ModelSpec {
            id: id.into(),
            ..model(Some(options))
        };
        let models = [
            named("large", vec![effort(&["low", "high"]), budget()]),
            named("small", vec![effort(&["low"])]),
        ];
        let options = [
            ("effort", text("low")),
            ("budget", OptionValue::Number(2048.0)),
        ];
        let chosen = selection(Some("large"), &options);
        let small = chosen.with_model(Some("small".into()), &models);
        assert_eq!(small.options.keys().collect::<Vec<_>>(), ["effort"]);
        // Only what both of them take in the same way counts for no model in particular.
        assert!(chosen.with_model(None, &models).options.is_empty());
        assert!(options_of(&models, None).is_empty());
    }
}
