//! One option of a model: what it is called, which values it takes, and what it adds to a request.

use gpui_kit::{
    component::{StyledExt as _, input::Textarea},
    prelude::*,
    *,
};
use mia_domain::{Choice, OptionKind, OptionSpec, OptionValue, ProviderId};
use mia_models::{Model, ModelOption, VALUE};
use serde_json::Value;

use super::{live_line, request::request_view, setup::Setup, words::Problem};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveLines, LiveText,
    TextSize as _, choice, form, option_control, pt, text_field,
};

/// The form for one option. Every sound change goes to the model at once. A new option is kept
/// here until it is added.
pub struct OptionForm {
    setup: Entity<Setup>,
    provider: ProviderId,
    model: usize,
    /// Which of the model's options it is, unless it is new.
    nth: Option<usize>,
    parts: Parts,
    label: Entity<LiveText<Problem>>,
    values: Entity<LiveText<Problem>>,
    min: Entity<LiveText<Problem>>,
    max: Entity<LiveText<Problem>>,
    step: Entity<LiveText<Problem>>,
    request: Entity<LiveLines<Problem>>,
}

/// An option in the making. `None` stands for a part that is missing or wrong.
#[derive(Clone)]
struct Parts {
    id: String,
    label: Option<String>,
    kind: Kind,
    values: Option<Vec<Choice>>,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
    request: Option<Value>,
    default: Option<OptionValue>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Choice,
    Switch,
    Number,
    Text,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Choice, Self::Switch, Self::Number, Self::Text];
}

impl Parts {
    fn new() -> Self {
        Self {
            id: String::new(),
            label: None,
            kind: Kind::Choice,
            values: None,
            min: Some(0.),
            max: Some(1.),
            step: Some(0.1),
            request: None,
            default: None,
        }
    }

    fn of(option: &ModelOption) -> Self {
        let mut parts = Self {
            id: option.spec.id.clone(),
            label: Some(option.spec.label.clone()),
            request: Some(option.request.clone()),
            default: option.spec.default.clone(),
            ..Self::new()
        };
        match &option.spec.kind {
            OptionKind::Choice(choices) => parts.values = Some(choices.clone()),
            OptionKind::Switch => parts.kind = Kind::Switch,
            OptionKind::Number { min, max, step } => {
                parts.kind = Kind::Number;
                (parts.min, parts.max, parts.step) = (Some(*min), Some(*max), Some(*step));
            }
            OptionKind::Text => parts.kind = Kind::Text,
        }
        parts
    }

    /// The option, once no part is missing or wrong.
    fn option(&self) -> Option<ModelOption> {
        let kind = match self.kind {
            Kind::Choice => OptionKind::Choice(self.values.clone()?),
            Kind::Switch => OptionKind::Switch,
            Kind::Number => OptionKind::Number {
                min: self.min?,
                max: self.max?,
                step: self.step?,
            },
            Kind::Text => OptionKind::Text,
        };
        let mut spec = OptionSpec {
            id: self.id.clone(),
            label: self.label.clone()?,
            kind,
            default: None,
        };
        // A default that the option does not take any more goes with the change.
        let default = self.default.clone();
        spec.default = default.filter(|value| spec.check(value).is_ok());
        let request = self.request.clone()?;
        Some(ModelOption { spec, request })
    }

    /// Reads the piece of JSON, which has to say where the value goes.
    fn read_request(&self, text: &str) -> Result<Value, Problem> {
        if text.is_empty() {
            return Err(Problem::Missing);
        }
        let request: Value = serde_json::from_str(text).map_err(|error| Problem::NotJson {
            line: error.line(),
            column: error.column(),
        })?;
        if !request.is_object() {
            return Err(Problem::NoObject);
        }
        let kind = match self.kind {
            Kind::Switch => OptionKind::Switch,
            _ => OptionKind::Text,
        };
        let spec = OptionSpec {
            id: String::new(),
            label: String::new(),
            kind,
            default: None,
        };
        let mut probe = Model::new("");
        probe.options.push(ModelOption {
            spec,
            request: request.clone(),
        });
        match probe.problems().is_empty() {
            true => Ok(request),
            false => Err(Problem::NoPlace),
        }
    }
}

impl OptionForm {
    pub fn new(
        setup: &Entity<Setup>,
        (provider, model): (ProviderId, usize),
        nth: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let known = setup.read(cx).model(provider, model);
        let option = nth.and_then(|nth| known?.1.options.get(nth));
        let parts = option.map_or_else(Parts::new, Parts::of);
        cx.new(|cx| {
            let this: WeakEntity<Self> = cx.entity().downgrade();
            let use_part = |use_text: UseText| {
                let this = this.clone();
                move |text: &str, cx: &mut App| {
                    let used = this.update(cx, |form, cx| {
                        let used = use_text(&mut form.parts, text);
                        form.apply(cx);
                        used
                    });
                    used.unwrap_or(Ok(()))
                }
            };
            let number = |number: Option<f64>| number.map(|it| it.to_string()).unwrap_or_default();
            let request = parts.request.as_ref().map(|request| format!("{request:#}"));
            let values = parts.values.as_deref().unwrap_or_default();
            let values: Vec<_> = values.iter().map(|choice| &*choice.value).collect();
            let label = parts.label.clone().unwrap_or_default();
            let placeholder = "{\n  \"reasoning\": {\n    \"effort\": \"{value}\"\n  }\n}";
            let max = LiveText::new(number(parts.max), "1", use_part(use_max), window, cx);
            let use_min = {
                let (use_min, max) = (use_part(use_min), max.clone());
                move |text: &str, cx: &mut App| {
                    let used = use_min(text, cx);
                    max.update(cx, LiveText::recheck);
                    used
                }
            };
            let form = Self {
                setup: setup.clone(),
                provider,
                model,
                nth,
                label: LiveText::new(label, "Reasoning effort", use_part(use_label), window, cx),
                values: LiveText::new(
                    values.join(", "),
                    "low, medium, high",
                    use_part(use_values),
                    window,
                    cx,
                ),
                min: LiveText::new(number(parts.min), "0", use_min, window, cx),
                max,
                step: LiveText::new(number(parts.step), "0.1", use_part(use_step), window, cx),
                request: LiveLines::with_lines(
                    request.unwrap_or_default(),
                    placeholder,
                    use_part(use_request),
                    window,
                    cx,
                ),
                parts,
            };
            for field in [&form.label, &form.values, &form.min, &form.max, &form.step] {
                cx.observe(field, |_, _, cx| cx.notify()).detach();
            }
            cx.observe(&form.request, |_, _, cx| cx.notify()).detach();
            cx.observe(setup, |_, _, cx| cx.notify()).detach();
            form
        })
    }

    /// Gives the model the option as it is now, unless it is new or not sound.
    fn apply(&mut self, cx: &mut Context<Self>) {
        if let (Some(nth), Some(option)) = (self.nth, self.parts.option()) {
            self.setup.update(cx, |setup, cx| {
                let change = |model: &mut Model| {
                    if let Some(known) = model.options.get_mut(nth) {
                        *known = option;
                    }
                };
                setup.change_model(self.provider, self.model, change, cx);
            });
        }
        cx.notify();
    }

    /// Adds a new option to the model, or says at each field what is still missing.
    pub fn add(this: &Entity<Self>, cx: &mut App) -> bool {
        let form = this.read(cx);
        let mut fields = vec![form.label.clone()];
        match form.parts.kind {
            Kind::Choice => fields.push(form.values.clone()),
            Kind::Number => fields.extend([&form.min, &form.max, &form.step].map(Clone::clone)),
            Kind::Switch | Kind::Text => {}
        }
        let request = form.request.clone();
        for field in fields {
            field.update(cx, |field, cx| field.insist(cx));
        }
        request.update(cx, |request, cx| request.insist(cx));
        this.update(cx, |form, cx| {
            let Some(mut option) = form.parts.option() else {
                return false;
            };
            form.setup.update(cx, |setup, cx| {
                let add = |model: &mut Model| {
                    option.spec.id = new_id(&option, &model.options);
                    model.options.push(option);
                };
                setup.change_model(form.provider, form.model, add, cx);
            });
            true
        })
    }

    fn choose_kind(this: &Entity<Self>, kind: Kind, cx: &mut App) {
        this.update(cx, |form, cx| {
            form.parts.kind = kind;
            form.apply(cx);
        });
        // A switch can do without a place for its value.
        let request = this.read(cx).request.clone();
        request.update(cx, LiveLines::recheck);
    }

    /// What mia sends when the option has its default or, without one, some other value.
    fn example(&self, l: Language, cx: &App) -> Option<impl IntoElement + use<>> {
        let option = self.parts.option()?;
        let (provider, model) = self.setup.read(cx).model(self.provider, self.model)?;
        let default = option.spec.default.clone();
        let value = default.unwrap_or_else(|| some_value(&option.spec.kind));
        let piece = option.piece(&value).ok()?;

        let mut model = model.clone();
        let id = option.spec.id.clone();
        match self.nth {
            Some(nth) => *model.options.get_mut(nth)? = option,
            None => model.options.push(option),
        }
        let chosen = [(id, value.clone())].into();
        let request = provider
            .request(&model, &chosen, &l.example_prompt())
            .ok()?;
        let shown = request_view(&request, piece.as_ref(), cx);
        Some(FormLine::new(l.with_value(&value), shown))
    }
}

type UseText = fn(&mut Parts, &str) -> Result<(), Problem>;

/// Keeps what a text means, or `None` if it means nothing.
fn put<T>(part: &mut Option<T>, read: Result<T, Problem>) -> Result<(), Problem> {
    let (value, result) = match read {
        Ok(value) => (Some(value), Ok(())),
        Err(problem) => (None, Err(problem)),
    };
    *part = value;
    result
}

fn use_label(parts: &mut Parts, text: &str) -> Result<(), Problem> {
    let label = Some(text.to_owned()).filter(|label| !label.is_empty());
    put(&mut parts.label, label.ok_or(Problem::Missing))
}

fn use_values(parts: &mut Parts, text: &str) -> Result<(), Problem> {
    let known = parts.values.take().unwrap_or_default();
    let mut values = Vec::<Choice>::new();
    for value in text.split([',', '，', '\n']).map(str::trim) {
        if value.is_empty() || values.iter().any(|choice| choice.value == value) {
            continue;
        }
        // The provider may have given it a better name.
        let same = known.iter().find(|choice| choice.value == value).cloned();
        values.push(same.unwrap_or_else(|| Choice {
            value: value.into(),
            label: value.into(),
        }));
    }
    let values = Some(values).filter(|values| !values.is_empty());
    put(&mut parts.values, values.ok_or(Problem::Missing))
}

fn number(text: &str) -> Result<f64, Problem> {
    let number = text.parse().ok().filter(|number: &f64| number.is_finite());
    number.ok_or(Problem::NotANumber)
}

/// The other end has to be read again after this, since it must lie above.
fn use_min(parts: &mut Parts, text: &str) -> Result<(), Problem> {
    parts.max = None;
    put(&mut parts.min, number(text))
}

fn use_max(parts: &mut Parts, text: &str) -> Result<(), Problem> {
    let min = parts.min.unwrap_or(f64::MIN);
    let above = |max: f64| {
        if max > min {
            Ok(max)
        } else {
            Err(Problem::NotAbove(min))
        }
    };
    put(&mut parts.max, number(text).and_then(above))
}

fn use_step(parts: &mut Parts, text: &str) -> Result<(), Problem> {
    let above = |step: f64| {
        if step > 0. {
            Ok(step)
        } else {
            Err(Problem::NotAbove(0.))
        }
    };
    put(&mut parts.step, number(text).and_then(above))
}

fn use_request(parts: &mut Parts, text: &str) -> Result<(), Problem> {
    let request = parts.read_request(text);
    put(&mut parts.request, request)
}

/// A value the option takes, to show what comes of it.
fn some_value(kind: &OptionKind) -> OptionValue {
    match kind {
        OptionKind::Choice(choices) => OptionValue::Text(
            choices
                .last()
                .map(|it| it.value.clone())
                .unwrap_or_default(),
        ),
        OptionKind::Switch => OptionValue::Switch(true),
        OptionKind::Number { max, .. } => OptionValue::Number(*max),
        OptionKind::Text => OptionValue::Text("…".into()),
    }
}

/// What choices of the option are kept under. It comes from the name of the option or, if that
/// has no letters for it, from the field that the value goes to.
fn new_id(option: &ModelOption, others: &[ModelOption]) -> String {
    let letters = |name: &str| {
        let words = name.split(|c: char| !c.is_ascii_alphanumeric());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        words.join("_").to_lowercase()
    };
    let names = [
        letters(&option.spec.label),
        field_of_value(&option.request)
            .map(letters)
            .unwrap_or_default(),
        "option".into(),
    ];
    let name = names
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_default();
    let is_free = |id: &String| others.iter().all(|other| other.spec.id != *id);
    let numbered = (2..).map(|n| format!("{name}_{n}"));
    [name.clone()]
        .into_iter()
        .chain(numbered)
        .find(is_free)
        .unwrap_or_default()
}

fn field_of_value(piece: &Value) -> Option<&str> {
    piece
        .as_object()?
        .iter()
        .find_map(|(name, inner)| match inner {
            Value::String(text) if text.contains(VALUE) => Some(name.as_str()),
            inner => field_of_value(inner),
        })
}

impl Render for OptionForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let p = cx.palette();
        let this = cx.entity();
        let kind = choice(
            "kind",
            Kind::ALL.map(|kind| l.kind(kind)),
            self.parts.kind as usize,
            move |nth, _, cx| Self::choose_kind(&this, Kind::ALL[nth], cx),
            cx,
        );
        let mut lines = vec![
            live_line(
                l.pick("Name of the option", "选项的名称"),
                &self.label,
                l,
                cx,
            ),
            FormLine::new(l.pick("Takes", "取值方式"), kind),
        ];
        match self.parts.kind {
            Kind::Choice => lines.push(
                live_line(l.pick("Allowed values", "可选的值"), &self.values, l, cx).hint(l.pick(
                    "As the provider writes them, with commas between them.",
                    "按服务商的写法，用逗号隔开。",
                )),
            ),
            Kind::Number => {
                let bounds = [
                    (l.pick("From", "最小"), &self.min),
                    (l.pick("To", "最大"), &self.max),
                    (l.pick("Step", "步长"), &self.step),
                ];
                let problem = bounds.iter().find_map(|(_, field)| {
                    field.read(cx).problem().map(|problem| l.complaint(problem))
                });
                let fields = bounds.map(|(name, field)| {
                    let field = text_field(field.read(cx).input(), name, cx);
                    div()
                        .h_flex()
                        .gap(pt(6.))
                        .child(div().list().text_color(p.soft).child(name))
                        .child(div().w(pt(64.)).child(field))
                });
                let fields = div().flex().flex_wrap().gap(pt(10.)).children(fields);
                lines.push(FormLine::new(l.pick("Range", "范围"), fields).problem(problem));
            }
            Kind::Switch | Kind::Text => {}
        }

        let name = l.pick("Adds to the request", "加进请求的内容");
        let request = self.request.read(cx);
        let problem = request.problem().map(|problem| l.complaint(problem));
        let field = Textarea::new(request.input())
            .aria_label(name)
            .h(pt(108.))
            .bg(p.card)
            .code();
        lines.push(
            FormLine::new(name, div().w_full().child(field))
                .hint(l.place_of(self.parts.kind))
                .problem(problem),
        );

        if let Some(option) = self.parts.option() {
            let this = cx.entity().downgrade();
            let set = move |value, _: &mut Window, cx: &mut App| {
                this.update(cx, |form, cx| {
                    form.parts.default = value;
                    form.apply(cx);
                })
                .ok();
            };
            // Its own default would be shown as what applies without one.
            let spec = OptionSpec {
                label: l.pick("Default value", "默认值").into(),
                default: None,
                ..option.spec.clone()
            };
            let control = option_control(
                "default",
                &spec,
                option.spec.default.as_ref(),
                set,
                window,
                cx,
            );
            lines.push(
                FormLine::new(l.pick("Default", "默认"), div().w_full().child(control)).hint(
                    l.pick(
                        "Sent when nothing else is chosen. Without one, the provider decides.",
                        "没有另外选择时就发送它。不设的话由服务商决定。",
                    ),
                ),
            );
        }
        let lines = lines.into_iter().map(IntoElement::into_any_element);
        let example = self.example(l, cx).map(IntoElement::into_any_element);
        form(lines.chain(example), cx)
    }
}

impl Language {
    fn kind(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Choice => self.pick("One of several", "几选一"),
            Kind::Switch => self.pick("On or off", "开关"),
            Kind::Number => self.pick("A number", "数字"),
            Kind::Text => self.pick("Any text", "任意文字"),
        }
    }

    fn place_of(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Switch => self.pick(
                "A piece of JSON. Without {value} in it, it is sent only when the switch is on.",
                "一段 JSON。里面没有 {value} 时，只在开关打开时发送。",
            ),
            _ => self.pick(
                "A piece of JSON, in which {value} stands for the value.",
                "一段 JSON，其中 {value} 代表所选的值。",
            ),
        }
    }

    fn with_value(self, value: &OptionValue) -> SharedString {
        let value = match value {
            OptionValue::Switch(true) => self.pick("on", "开").into(),
            OptionValue::Switch(false) => self.pick("off", "关").into(),
            OptionValue::Number(number) => number.to_string(),
            OptionValue::Text(text) => text.clone(),
        };
        match self {
            Self::English => format!("With “{value}”, mia sends"),
            Self::Chinese => format!("取“{value}”时，mia 会发送"),
        }
        .into()
    }
}
