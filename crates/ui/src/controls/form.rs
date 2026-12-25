use std::{ops::RangeInclusive, time::Duration};

use gpui_kit::{
    base::input::{InputBaseState, InputMode, InputModeKind, TextareaMode},
    component::{
        StyledExt as _,
        input::{InputEvent, InputState, TextareaState},
        switch::Switch,
    },
    prelude::*,
    *,
};

use super::spoken;
use crate::{ActivePalette as _, Icon, STRONG, Surfaces as _, TextSize as _, height, pt};

/// Lines that belong together on one card, with hairlines between them. Any other element can
/// be a line too.
pub fn form<E: IntoElement>(lines: impl IntoIterator<Item = E>, cx: &App) -> Div {
    rows(lines, cx).card(cx)
}

/// The same without a card, for where they lie on one already.
pub fn rows<E: IntoElement>(lines: impl IntoIterator<Item = E>, cx: &App) -> Div {
    let p = cx.palette();
    let mut rows = div().v_flex().w_full();
    for (nth, line) in lines.into_iter().enumerate() {
        if nth > 0 {
            rows = rows.child(div().h(pt(1.)).mx(pt(14.)).bg(p.line));
        }
        rows = rows.child(line);
    }
    rows
}

/// The name over a [`form`], with a sentence about it if the name does not say enough.
pub fn form_name(name: impl Into<SharedString>, about: Option<&'static str>, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .v_flex()
        .gap(pt(2.))
        .pt(pt(10.))
        .child(spoken(name).list().font_weight(STRONG))
        .children(about.map(|about| spoken(about).list().text_color(p.soft)))
}

/// One line of a [`form`]: what it is about beside its control, or above it where there is little
/// room. What is wrong with the value stands beneath the control.
#[derive(IntoElement)]
pub struct FormLine {
    name: SharedString,
    hint: Option<SharedString>,
    control: AnyElement,
    is_small: bool,
    note: Option<AnyElement>,
    problem: Option<SharedString>,
}

impl FormLine {
    /// A field says its name to screen readers itself. For all other controls, the line does.
    pub fn new(name: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self {
            name: name.into(),
            hint: None,
            control: control.into_any_element(),
            is_small: false,
            note: None,
            problem: None,
        }
    }

    /// What the user should know before they fill it in.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// The control is as small as a switch or a number, so the words get the rest of the width.
    pub fn small(mut self) -> Self {
        self.is_small = true;
        self
    }

    /// Something beneath the control that comes of its value.
    pub fn note(mut self, note: Option<impl IntoElement>) -> Self {
        self.note = note.map(IntoElement::into_any_element);
        self
    }

    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    /// What is wrong according to somebody else, if nothing is wrong with the value itself.
    pub fn or_problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = self.problem.or(problem.map(Into::into));
        self
    }
}

impl RenderOnce for FormLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let about = div()
            .v_flex()
            .gap(pt(2.))
            // Beside the control it keeps its width, and above it takes all there is.
            .flex_basis(pt(168.))
            .flex_grow(1.)
            .min_w_0()
            .child(div().list().font_weight(STRONG).child(self.name.clone()))
            .children(
                self.hint
                    .map(|hint| spoken(hint).second().text_color(p.faint)),
            );
        let control = div()
            .v_flex()
            .items_end()
            .gap(pt(6.))
            .min_w_0()
            .map(|control| match self.is_small {
                true => control.max_w(relative(0.6)),
                false => control.flex_basis(pt(232.)).flex_grow(1000.),
            })
            .child(self.control)
            .children(self.problem.map(|problem| problem_note(problem, cx)))
            .children(self.note);
        div()
            .id(ElementId::Name(self.name.clone()))
            .role(Role::Group)
            .aria_label(self.name)
            .test_support()
            .flex()
            .flex_wrap()
            .items_center()
            .min_h(height::SETTING)
            .gap_x(pt(16.))
            .gap_y(pt(6.))
            .px(pt(12.))
            .py(pt(8.))
            .child(about)
            .child(control)
    }
}

/// Says in words what is wrong, right where it is wrong.
pub fn problem_note(problem: impl Into<SharedString>, cx: &App) -> impl Styled + IntoElement {
    let problem = problem.into();
    div()
        .id("problem")
        .role(Role::Alert)
        .aria_label(problem.clone())
        .test_support()
        .flex()
        .max_w_full()
        .gap(pt(6.))
        .list()
        .text_color(cx.palette().red.text)
        .child(Icon::Problem.regular().mt(pt(3.)).flex_none())
        .child(div().min_w_0().child(problem))
}

/// Turns something on or off. Its name is read out; the label beside it is up to the caller.
pub fn switch(id: impl Into<ElementId>, name: impl Into<SharedString>, on: bool) -> Switch {
    Switch::new(id).checked(on).accessibility_label(name)
}

/// How long the user has to finish what they type before they are told that it is wrong.
const PATIENCE: Duration = Duration::from_millis(800);

type Use<P> = Box<dyn Fn(&str, &mut App) -> Result<(), P>>;

/// A [`LiveText`] of several lines.
pub type LiveLines<P> = LiveText<P, TextareaMode>;

/// The text of a field that takes effect as soon as it makes sense, without a button.
///
/// A text that makes no sense has no effect. The user is told once they stop typing or leave the
/// field, and from then on with every letter until it is right.
pub struct LiveText<P, M: InputModeKind = InputMode> {
    input: Entity<InputBaseState<M>>,
    /// Uses the text, or says why it cannot.
    use_text: Use<P>,
    problem: Option<P>,
    told: bool,
    telling: Option<Task<()>>,
}

impl<P: 'static> LiveText<P> {
    /// `use_text` is called with every change. It must not touch this text.
    pub fn new(
        text: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        use_text: impl Fn(&str, &mut App) -> Result<(), P> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(text)
        });
        Self::over(input, use_text, cx)
    }
}

impl<P: 'static> LiveLines<P> {
    /// As [`LiveText::new`] does, for a text of several lines. The field grows with it, from so
    /// many rows to so many.
    pub fn with_lines(
        text: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        rows: RangeInclusive<usize>,
        use_text: impl Fn(&str, &mut App) -> Result<(), P> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(*rows.start(), *rows.end())
                .placeholder(placeholder)
                .default_value(text)
        });
        Self::over(input, use_text, cx)
    }
}

impl<P: 'static, M: InputModeKind> LiveText<P, M> {
    fn over(
        input: Entity<InputBaseState<M>>,
        use_text: impl Fn(&str, &mut App) -> Result<(), P> + 'static,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            cx.subscribe(&input, |this: &mut Self, _, event, cx| match event {
                InputEvent::Change => this.recheck(cx),
                // In a text of several lines the user goes on after it.
                InputEvent::PressEnter { .. } if M::MULTI_LINE => {}
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.tell(cx),
                InputEvent::Focus => {}
            })
            .detach();
            Self {
                input,
                use_text: Box::new(use_text),
                problem: None,
                told: false,
                telling: None,
            }
        })
    }

    pub fn input(&self) -> &Entity<InputBaseState<M>> {
        &self.input
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// What is wrong with the text, once the user is to know.
    pub fn problem(&self) -> Option<&P> {
        self.problem.as_ref().filter(|_| self.told)
    }

    /// Uses the text as it is, although it may never have been touched, and says whether that
    /// worked.
    pub fn insist(&mut self, cx: &mut Context<Self>) -> bool {
        self.recheck(cx);
        self.tell(cx);
        self.problem.is_none()
    }

    /// Uses the text again, because what decides whether it makes sense has changed.
    pub fn recheck(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        self.problem = (self.use_text)(text.trim(), cx).err();
        self.told &= self.problem.is_some();
        // An empty field is not wrong before the user has left it.
        let is_news = self.problem.is_some() && !self.told && !text.trim().is_empty();
        self.telling = is_news.then(|| {
            cx.spawn(async |this, cx| {
                cx.background_executor().timer(PATIENCE).await;
                this.update(cx, Self::tell).ok();
            })
        });
        cx.notify();
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        self.telling = None;
        self.told = self.problem.is_some();
        cx.notify();
    }
}
