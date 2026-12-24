use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{Choice, ModelSpec, OptionKind, OptionSpec, OptionValue, Selection};

use super::tabs::tabs;
use crate::{ActiveLanguage as _, ActivePalette as _, Surfaces as _, TextSize as _, pt, radius};

/// How hard a model thinks, in the agent's own word, and how far up that is.
#[derive(Clone, Debug, PartialEq)]
pub struct Effort {
    pub word: SharedString,
    /// Counted from the least, which is 0.
    level: usize,
    of: usize,
}

impl Effort {
    /// `None` if the model has no levels, or if nobody has said which one applies.
    pub fn of(model: &ModelSpec, selection: &Selection) -> Option<Self> {
        let (spec, levels) = (model.options.iter().flatten())
            .find_map(|spec| levels(spec).map(|levels| (spec, levels)))?;
        let value = selection.options.get(&spec.id).or(spec.default.as_ref());
        let level = position(levels, value?)?;
        Some(Self {
            word: levels[level].label.clone().into(),
            level,
            of: levels.len(),
        })
    }

    /// Small bars that rise as far as the level goes.
    pub fn bars(&self, cx: &App) -> Div {
        bars(self.level, self.of, cx)
    }
}

/// The levels of an option that says how hard a model thinks, from the least to the most.
pub(super) fn levels(spec: &OptionSpec) -> Option<&[Choice]> {
    match &spec.kind {
        OptionKind::Choice(levels) if spec.sets_effort => Some(levels),
        _ => None,
    }
}

fn position(levels: &[Choice], value: &OptionValue) -> Option<usize> {
    let is_it = |level: &Choice| matches!(value, OptionValue::Text(text) if *text == level.value);
    levels.iter().position(is_it)
}

fn bars(level: usize, of: usize, cx: &App) -> Div {
    let p = cx.palette();
    let bars = (0..of).map(|nth| {
        let height = 4. + 6. * nth as f32 / of.saturating_sub(1).max(1) as f32;
        div()
            .w(pt(2.5))
            .h(pt(height))
            .rounded(pt(1.))
            .bg(if nth <= level { p.soft } else { p.track })
    });
    div()
        .flex()
        .flex_none()
        .items_end()
        .gap(pt(1.5))
        .h(pt(10.))
        .children(bars)
}

/// All levels side by side over the whole width, and before them what applies without a choice.
pub(super) fn effort_choice(
    spec: &OptionSpec,
    levels: &[Choice],
    value: Option<&OptionValue>,
    on_choose: impl Fn(Option<OptionValue>, &mut Window, &mut App) + 'static,
    cx: &App,
) -> base::Tabs {
    let of = levels.len();
    let level = |nth: usize, level: &Choice| (level.label.clone(), Some(nth));
    let all = std::iter::once((cx.language().default().to_owned(), None))
        .chain(levels.iter().enumerate().map(|(nth, it)| level(nth, it)));
    let segments = all.map(|(word, nth)| {
        let word = SharedString::from(word);
        let look = move |tab: base::Tab, chosen: bool| {
            let tab = tab.flex_1().min_w_0().h(pt(36.)).rounded(pt(5.));
            if chosen { tab.thumb(cx) } else { tab }
        };
        let content = div()
            .v_flex()
            .w_full()
            .items_center()
            .gap(pt(2.))
            .child(div().h(pt(10.)).children(nth.map(|nth| bars(nth, of, cx))))
            .child(div().max_w_full().truncate().label().child(word.clone()));
        (word, look, content)
    });
    let values: Vec<_> = std::iter::once(None)
        .chain((levels.iter()).map(|it| Some(OptionValue::Text(it.value.clone()))))
        .collect();
    let chosen = values.iter().position(|it| it.as_ref() == value);
    let on_choose = move |nth: usize, window: &mut Window, cx: &mut App| {
        on_choose(values[nth].clone(), window, cx);
    };
    tabs("effort", segments, chosen.unwrap_or(0), on_choose, cx)
        .aria_label(spec.label.clone())
        .w_full()
        .p(pt(2.))
        .rounded(radius::CONTROL)
        .bg(cx.palette().quiet)
}

#[cfg(test)]
mod tests {
    use mia_domain::{Choice, ModelSpec, OptionKind, OptionSpec, OptionValue, Selection};

    use super::Effort;

    fn model(default: Option<&str>) -> ModelSpec {
        let level = |it: &str| Choice {
            value: it.to_lowercase(),
            label: it.into(),
        };
        ModelSpec {
            id: "gpt".into(),
            name: "GPT".into(),
            context_window: None,
            output_limit: None,
            options: Some(vec![OptionSpec {
                id: "effort".into(),
                label: "Effort".into(),
                kind: OptionKind::Choice(["Low", "Medium", "High"].map(level).into()),
                default: default.map(|it| OptionValue::Text(it.into())),
                sets_effort: true,
            }]),
        }
    }

    #[test]
    fn effort_is_what_was_chosen_or_else_what_the_model_does_by_itself() {
        let chosen = |level: &str| Selection {
            model: None,
            options: [("effort".into(), OptionValue::Text(level.into()))].into(),
        };
        let level = |model: &ModelSpec, selection: &Selection| {
            Effort::of(model, selection).map(|it| (it.word.to_string(), it.level, it.of))
        };
        let nothing = Selection::default();
        assert_eq!(
            level(&model(None), &chosen("high")),
            Some(("High".into(), 2, 3))
        );
        assert_eq!(
            level(&model(Some("medium")), &nothing),
            Some(("Medium".into(), 1, 3))
        );
        assert_eq!(level(&model(None), &nothing), None);
        assert_eq!(level(&model(None), &chosen("gone")), None);
    }
}
