//! Puts the models an adapter has found and the context windows it knows into one form.

use std::collections::{HashMap, HashSet};

use mia_domain::{ModelSpec, OptionKind, OptionSpec};

/// One discovered model before catalog-wide normalization.
pub(crate) struct CatalogEntry {
    pub spec: ModelSpec,
    /// Disambiguates models that share a display name before falling back to [`ModelSpec::id`].
    pub qualifier: Option<String>,
}

impl CatalogEntry {
    pub fn new(spec: ModelSpec) -> Self {
        Self {
            spec,
            qualifier: None,
        }
    }

    pub fn with_qualifier(spec: ModelSpec, qualifier: impl Into<String>) -> Self {
        Self {
            spec,
            qualifier: Some(qualifier.into()),
        }
    }
}

/// Whether an option gives the user anything to choose.
pub(crate) fn keeps_option(option: &OptionSpec) -> bool {
    match &option.kind {
        OptionKind::Choice(choices) => choices.len() > 1,
        OptionKind::Switch | OptionKind::Number { .. } | OptionKind::Text => true,
    }
}

pub(crate) fn normalize_models(
    entries: impl IntoIterator<Item = CatalogEntry>,
    default: Option<&str>,
    exclude: &[&str],
) -> Vec<ModelSpec> {
    let mut seen_ids = HashSet::new();
    let mut normalized = Vec::new();
    for mut entry in entries {
        if entry.spec.id.trim().is_empty()
            || exclude.contains(&entry.spec.id.as_str())
            || !seen_ids.insert(entry.spec.id.clone())
        {
            continue;
        }
        if entry.spec.name.trim().is_empty() {
            entry.spec.name = entry.spec.id.clone();
        }
        entry.spec.context_window = entry.spec.context_window.filter(|&n| n > 0);
        entry.spec.output_limit = entry.spec.output_limit.filter(|&n| n > 0);
        if let Some(options) = &mut entry.spec.options {
            options.retain(keeps_option);
        }
        normalized.push(entry);
    }

    if let Some(default) = default
        .map(str::trim)
        .filter(|id| !id.is_empty() && !exclude.contains(id))
    {
        match normalized.iter().position(|entry| entry.spec.id == default) {
            Some(index) => normalized[..=index].rotate_right(1),
            None => normalized.insert(
                0,
                CatalogEntry::new(ModelSpec {
                    id: default.to_owned(),
                    name: default.to_owned(),
                    context_window: None,
                    output_limit: None,
                    options: None,
                }),
            ),
        }
    }

    disambiguate_names(&mut normalized);
    normalized.into_iter().map(|entry| entry.spec).collect()
}

fn disambiguate_names(entries: &mut [CatalogEntry]) {
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
    for entry in entries.iter() {
        *name_counts.entry(entry.spec.name.clone()).or_default() += 1;
        if let Some(qualifier) = clean_qualifier(entry.qualifier.as_deref()) {
            *pair_counts
                .entry((entry.spec.name.clone(), qualifier.to_owned()))
                .or_default() += 1;
        }
    }

    for entry in entries.iter_mut() {
        if name_counts.get(&entry.spec.name).copied().unwrap_or(0) <= 1 {
            continue;
        }
        let qualifier = match clean_qualifier(entry.qualifier.as_deref()) {
            Some(qualifier)
                if pair_counts
                    .get(&(entry.spec.name.clone(), qualifier.to_owned()))
                    .copied()
                    .unwrap_or(0)
                    == 1 =>
            {
                qualifier
            }
            _ => &entry.spec.id,
        };
        entry.spec.name = qualify_name(&entry.spec.name, qualifier);
    }

    let mut after_counts: HashMap<String, usize> = HashMap::new();
    for entry in entries.iter() {
        *after_counts.entry(entry.spec.name.clone()).or_default() += 1;
    }
    for entry in entries.iter_mut() {
        if after_counts.get(&entry.spec.name).copied().unwrap_or(0) > 1 {
            entry.spec.name = qualify_name(&entry.spec.name, &entry.spec.id);
        }
    }
}

fn clean_qualifier(qualifier: Option<&str>) -> Option<&str> {
    qualifier.map(str::trim).filter(|it| !it.is_empty())
}

fn qualify_name(name: &str, qualifier: &str) -> String {
    let tag = format!("({qualifier})");
    if qualifier.is_empty() || name == qualifier || name.contains(&tag) {
        name.to_owned()
    } else {
        format!("{name} ({qualifier})")
    }
}

/// Resolves a model's context window when a custom gateway rewrites the model ID on replies.
#[derive(Default)]
pub(crate) struct ContextWindows {
    known: HashMap<String, u64>,
    turn: HashMap<String, u64>,
    requested: Option<String>,
    reply: Option<String>,
    refused: Option<String>,
}

impl ContextWindows {
    pub fn set_requested(&mut self, model: Option<&str>) {
        self.requested = non_empty_owned(model);
        self.refused = None;
    }

    pub fn clear_requested_after_fallback(&mut self) {
        self.refused = self.requested.take();
    }

    pub fn set_reply(&mut self, model: Option<&str>) {
        self.reply = non_empty_owned(model);
    }

    pub fn remember<I, S>(&mut self, windows: I)
    where
        I: IntoIterator<Item = (S, u64)>,
        S: AsRef<str>,
    {
        for (model, window) in windows {
            if let Some(model) = non_empty_owned(Some(model.as_ref()))
                && window > 0
            {
                self.known.insert(model, window);
            }
        }
    }

    pub fn remember_turn<I, S>(&mut self, windows: I)
    where
        I: IntoIterator<Item = (S, u64)>,
        S: AsRef<str>,
    {
        for (model, window) in windows {
            if let Some(model) = non_empty_owned(Some(model.as_ref()))
                && window > 0
            {
                self.known.insert(model.clone(), window);
                self.turn.insert(model, window);
            }
        }
    }

    pub fn resolve(&self, model: &str) -> Option<u64> {
        let lookup =
            |id: &str| -> Option<u64> { self.turn.get(id).or_else(|| self.known.get(id)).copied() };
        if let Some(model) = non_empty(Some(model))
            && let Some(window) = lookup(model)
        {
            return Some(window);
        }
        if let Some(requested) = self.requested.as_deref()
            && let Some(window) = lookup(requested)
        {
            return Some(window);
        }
        if let Some(reply) = self.reply.as_deref()
            && let Some(window) = lookup(reply)
        {
            return Some(window);
        }
        if self.turn.len() == 1 {
            return self.turn.values().next().copied();
        }
        if self.known.len() == 1 {
            let (only_model, &window) = self.known.iter().next()?;
            if self.refused.as_deref() != Some(only_model.as_str()) {
                return Some(window);
            }
        }
        None
    }

    pub fn end_turn(&mut self) {
        self.turn.clear();
        self.reply = None;
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|it| !it.is_empty())
}

fn non_empty_owned(value: Option<&str>) -> Option<String> {
    non_empty(value).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use mia_domain::{Choice, OptionValue};

    use super::*;

    fn choice_option(id: &str, levels: &[&str]) -> OptionSpec {
        OptionSpec {
            id: id.into(),
            label: id.into(),
            kind: OptionKind::Choice(
                levels
                    .iter()
                    .map(|level| Choice {
                        value: (*level).into(),
                        label: (*level).into(),
                    })
                    .collect(),
            ),
            default: levels
                .first()
                .map(|first| OptionValue::Text((*first).into())),
            sets_effort: id == "effort",
        }
    }

    fn switch_option(id: &str) -> OptionSpec {
        OptionSpec {
            id: id.into(),
            label: id.into(),
            kind: OptionKind::Switch,
            default: Some(OptionValue::Switch(false)),
            sets_effort: false,
        }
    }

    fn spec(id: &str, name: &str, options: Option<Vec<OptionSpec>>) -> ModelSpec {
        ModelSpec {
            id: id.into(),
            name: name.into(),
            context_window: None,
            output_limit: None,
            options,
        }
    }

    #[test]
    fn placeholder_ids_and_degenerate_choice_options_are_left_out() {
        let entries = [
            CatalogEntry::new(spec("   ", "Blank", None)),
            CatalogEntry::new(spec("default", "Default (recommended)", None)),
            CatalogEntry::new(ModelSpec {
                context_window: Some(0),
                output_limit: Some(16_000),
                ..spec(
                    "fast",
                    "Fast",
                    Some(vec![
                        choice_option("empty", &[]),
                        choice_option("only_one", &["medium"]),
                        choice_option("effort", &["low", "high"]),
                        switch_option("fastMode"),
                    ]),
                )
            }),
            CatalogEntry::new(spec("fast", "Duplicate ID", None)),
        ];

        let models = normalize_models(entries, None, &["default"]);
        assert_eq!(
            models,
            [ModelSpec {
                id: "fast".into(),
                name: "Fast".into(),
                context_window: None,
                output_limit: Some(16_000),
                options: Some(vec![
                    choice_option("effort", &["low", "high"]),
                    switch_option("fastMode"),
                ]),
            }]
        );
    }

    #[test]
    fn shared_display_names_are_disambiguated_without_double_appending() {
        let entries = [
            CatalogEntry::new(spec("opus", "Opus", None)),
            CatalogEntry::with_qualifier(spec("openai/gpt-5", "Flagship", None), "OpenAI"),
            CatalogEntry::with_qualifier(
                spec("anthropic/claude-sonnet-4-6", "Flagship", None),
                "Anthropic",
            ),
            CatalogEntry::with_qualifier(spec("custom/a", "Flash", None), "Custom"),
            CatalogEntry::with_qualifier(spec("custom/b", "Flash", None), "Custom"),
            CatalogEntry::new(spec("sonnet", "custom-flash:1017", None)),
            CatalogEntry::new(spec("custom-flash:1017", "custom-flash:1017", None)),
            CatalogEntry::with_qualifier(spec("openai/tagged", "Tagged (OpenAI)", None), "OpenAI"),
            CatalogEntry::with_qualifier(spec("azure/tagged", "Tagged (OpenAI)", None), "Azure"),
        ];

        let models = normalize_models(entries, None, &[]);
        let pairs: Vec<(&str, &str)> = models
            .iter()
            .map(|m| (m.id.as_str(), m.name.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("opus", "Opus"),
                ("openai/gpt-5", "Flagship (OpenAI)"),
                ("anthropic/claude-sonnet-4-6", "Flagship (Anthropic)"),
                ("custom/a", "Flash (custom/a)"),
                ("custom/b", "Flash (custom/b)"),
                ("sonnet", "custom-flash:1017 (sonnet)"),
                ("custom-flash:1017", "custom-flash:1017"),
                ("openai/tagged", "Tagged (OpenAI)"),
                ("azure/tagged", "Tagged (OpenAI) (Azure)"),
            ]
        );
    }

    #[test]
    fn configured_default_is_promoted_or_prepended_when_unlisted() {
        let entries = || {
            [
                CatalogEntry::new(spec("first", "First", Some(vec![]))),
                CatalogEntry::new(spec(
                    "second",
                    "Second",
                    Some(vec![choice_option("effort", &["low", "high"])]),
                )),
                CatalogEntry::new(spec("third", "custom/gateway", Some(vec![]))),
            ]
        };

        let promoted = normalize_models(entries(), Some("second"), &[]);
        let promoted_ids: Vec<&str> = promoted.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(promoted_ids, ["second", "first", "third"]);
        assert_eq!(promoted[0].options.as_ref().map(Vec::len), Some(1));

        let synthetic = normalize_models(entries(), Some("custom/gateway"), &[]);
        assert_eq!(
            synthetic[0],
            ModelSpec {
                id: "custom/gateway".into(),
                name: "custom/gateway".into(),
                context_window: None,
                output_limit: None,
                options: None,
            }
        );
        let pairs: Vec<(&str, &str)> = synthetic
            .iter()
            .map(|m| (m.id.as_str(), m.name.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("custom/gateway", "custom/gateway"),
                ("first", "First"),
                ("second", "Second"),
                ("third", "custom/gateway (third)"),
            ]
        );

        let blank_default = normalize_models(entries(), Some("   "), &[]);
        assert_eq!(blank_default.len(), 3);
        let excluded_default = normalize_models(entries(), Some("default"), &["default"]);
        assert_eq!(excluded_default.len(), 3);
    }
}
