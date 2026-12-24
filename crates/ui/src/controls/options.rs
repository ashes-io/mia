use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    component::{
        Icon, StyledExt as _,
        input::{InputEvent, InputState},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    prelude::*,
    *,
};
use mia_domain::{OptionError, OptionKind, OptionSpec, OptionValue};

use super::{button, choice, text_field};
use crate::{ActiveLanguage as _, ActivePalette as _, Language, TextSize as _};

type Report = Rc<dyn Fn(Option<OptionValue>, &mut Window, &mut App)>;

/// The control for one option of a model, whatever kind it is. Nothing chosen is a choice too:
/// it leaves the option to the agent or provider, and is what the control shows for `None`.
///
/// `on_change` only gets what the option accepts. The caller keeps it, and passes it in again.
/// What is typed until then is kept here under `id`, which has to be different for each control of
/// a view.
/// The name of the option is read out; the label beside the control is up to the caller.
pub fn option_control<Id, OnChange>(
    id: Id,
    spec: &OptionSpec,
    value: Option<&OptionValue>,
    on_change: OnChange,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<Id, OnChange>
where
    Id: Into<ElementId>,
    OnChange: Fn(Option<OptionValue>, &mut Window, &mut App) + 'static,
{
    let id = id.into();
    let on_change: Report = Rc::new(on_change);
    let control = match &spec.kind {
        OptionKind::Choice(_) => pick(spec, value, on_change, cx).into_any_element(),
        OptionKind::Switch => switch(value, on_change, cx).into_any_element(),
        OptionKind::Number { .. } | OptionKind::Text => div()
            .w_full()
            .child(field(id.clone(), spec, value, on_change, window, cx))
            .into_any_element(),
    };
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(spec.label.clone())
        .test_support()
        .flex()
        .min_w_0()
        .child(control)
}

fn pick(
    spec: &OptionSpec,
    value: Option<&OptionValue>,
    on_change: Report,
    cx: &App,
) -> impl IntoElement {
    let choices = match &spec.kind {
        OptionKind::Choice(choices) => &choices[..],
        _ => &[],
    };
    let values = choices
        .iter()
        .map(|choice| Some(OptionValue::Text(choice.value.clone())));
    let values: Vec<_> = std::iter::once(None).chain(values).collect();
    let unchosen = cx.language().unchosen(spec);
    let name = |value: Option<&OptionValue>| {
        value.map_or_else(|| unchosen.clone(), |value| name(spec, value))
    };
    long_choice(
        "choose",
        name(value),
        values.iter().map(|it| name(it.as_ref())).collect(),
        values.iter().position(|it| it.as_ref() == value),
        move |nth, window, cx| on_change(values[nth].clone(), window, cx),
        cx,
    )
}

/// A choice among names that may be many or long: they are in a list that opens from what is
/// `shown` now.
pub fn long_choice<OnChange>(
    id: &'static str,
    shown: SharedString,
    names: Vec<SharedString>,
    chosen: Option<usize>,
    on_change: OnChange,
    cx: &App,
) -> impl IntoElement + use<OnChange>
where
    OnChange: Fn(usize, &mut Window, &mut App) + 'static,
{
    let on_change = Rc::new(on_change);
    button(id, shown)
        .max_w_full()
        .child(
            Icon::new(IconName::ChevronDown)
                .size(px(14.))
                .text_color(cx.palette().faint),
        )
        .dropdown_menu(move |menu, _, _| {
            let names = names.iter().cloned().enumerate();
            names.fold(menu.min_w(px(160.)), |menu, (nth, name)| {
                let on_change = on_change.clone();
                menu.item(
                    PopupMenuItem::new(name)
                        .checked(chosen == Some(nth))
                        .on_click(move |_, window, cx| on_change(nth, window, cx)),
                )
            })
        })
}

fn switch(value: Option<&OptionValue>, on_change: Report, cx: &App) -> impl IntoElement {
    let l = cx.language();
    let values = [None, Some(true), Some(false)];
    let value = match value {
        Some(OptionValue::Switch(on)) => Some(*on),
        _ => None,
    };
    let labels = [
        l.pick("Default", "默认"),
        l.pick("On", "开"),
        l.pick("Off", "关"),
    ];
    let chosen = values.iter().position(|it| *it == value).unwrap_or(0);
    choice(
        "switch",
        labels,
        chosen,
        move |nth, window, cx| on_change(values[nth].map(OptionValue::Switch), window, cx),
        cx,
    )
}

/// What is being typed. It may be no value yet.
struct Draft {
    input: Entity<InputState>,
    spec: OptionSpec,
    /// What the caller has, as far as the draft knows.
    value: Option<OptionValue>,
    error: Option<OptionError>,
    /// What the empty field says.
    unchosen: SharedString,
    on_change: Report,
    _typing: Subscription,
}

impl Draft {
    fn new(
        spec: &OptionSpec,
        on_change: Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let typing = cx.subscribe_in(&input, window, |draft, _, event, window, cx| {
            if matches!(event, InputEvent::Change) {
                draft.read(window, cx);
            }
        });
        Self {
            input,
            spec: spec.clone(),
            value: None,
            error: None,
            unchosen: SharedString::default(),
            on_change,
            _typing: typing,
        }
    }

    /// Takes in what the caller has now. What is being typed stays, unless that is something else.
    fn update(
        &mut self,
        spec: &OptionSpec,
        value: Option<&OptionValue>,
        on_change: Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_change = on_change;
        self.spec.clone_from(spec);
        if self.value.as_ref() != value {
            self.value = value.cloned();
            self.error = None;
            let text = value.map(|value| name(spec, value)).unwrap_or_default();
            self.input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
        let unchosen = cx.language().unchosen(spec);
        if self.unchosen != unchosen {
            self.unchosen = unchosen.clone();
            self.input
                .update(cx, |input, cx| input.set_placeholder(unchosen, window, cx));
        }
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        let read = match (text.trim(), &self.spec.kind) {
            ("", _) => Ok(None),
            (text, OptionKind::Number { .. }) => text
                .parse()
                .map(|number| Some(OptionValue::Number(number)))
                .map_err(|_| OptionError::WrongType),
            (text, _) => Ok(Some(OptionValue::Text(text.into()))),
        };
        let read = read.and_then(|value| match &value {
            Some(it) => self.spec.check(it).map(|()| value),
            None => Ok(value),
        });
        match read {
            Err(error) => self.error = Some(error),
            Ok(value) => {
                self.error = None;
                if self.value != value {
                    self.value.clone_from(&value);
                    let on_change = self.on_change.clone();
                    window.defer(cx, move |window, cx| on_change(value, window, cx));
                }
            }
        }
        cx.notify();
    }
}

fn field(
    id: ElementId,
    spec: &OptionSpec,
    value: Option<&OptionValue>,
    on_change: Report,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let draft = window.use_keyed_state((id, "draft"), cx, |window, cx| {
        Draft::new(spec, on_change.clone(), window, cx)
    });
    draft.update(cx, |draft, cx| {
        draft.update(spec, value, on_change, window, cx);
    });
    let state = draft.read(cx);
    let error = state.error.as_ref().map(|error| cx.language().wrong(error));
    div()
        .v_flex()
        .w_full()
        .gap(px(4.))
        .child(text_field(&state.input, spec.label.clone(), cx))
        .children(error.map(|error| {
            div()
                .id("error")
                .role(Role::Alert)
                .aria_label(error.clone())
                .test_support()
                .label()
                .text_color(cx.palette().removed)
                .child(error)
        }))
}

/// How a value of the option is written.
fn name(spec: &OptionSpec, value: &OptionValue) -> SharedString {
    match value {
        OptionValue::Text(text) => {
            let choices = match &spec.kind {
                OptionKind::Choice(choices) => &choices[..],
                _ => &[],
            };
            let choice = choices.iter().find(|choice| choice.value == *text);
            choice.map_or(text, |choice| &choice.label).clone().into()
        }
        OptionValue::Number(number) => number.to_string().into(),
        OptionValue::Switch(on) => on.to_string().into(),
    }
}

impl Language {
    /// What stands where nothing is chosen.
    fn unchosen(self, spec: &OptionSpec) -> SharedString {
        let default = self.pick("Default", "默认");
        match (&spec.default, self) {
            (None, _) => default.into(),
            (Some(value), Self::English) => format!("{default} ({})", name(spec, value)).into(),
            (Some(value), Self::Chinese) => format!("{default}（{}）", name(spec, value)).into(),
        }
    }

    fn wrong(self, error: &OptionError) -> SharedString {
        match (error, self) {
            (OptionError::OutOfRange { min, max }, Self::English) => {
                format!("Has to be between {min} and {max}").into()
            }
            (OptionError::OutOfRange { min, max }, Self::Chinese) => {
                format!("要在 {min} 和 {max} 之间").into()
            }
            (OptionError::OffStep { min, step }, Self::English) => {
                format!("Goes up from {min} in steps of {step}").into()
            }
            (OptionError::OffStep { min, step }, Self::Chinese) => {
                format!("从 {min} 开始，每次增加 {step}").into()
            }
            (OptionError::WrongType, _) => self.pick("Has to be a number", "要填一个数字").into(),
            (OptionError::NoSuchOption | OptionError::NotAChoice, _) => self
                .pick("The model does not take this", "模型不接受这个值")
                .into(),
        }
    }
}
