use std::{collections::BTreeSet, rc::Rc};

use gpui_kit::{
    assets::IconName,
    base,
    component::{
        Disableable as _, Icon, StyledExt as _,
        animation::ease_out_cubic,
        button::{Button, ButtonCustomVariant, ButtonVariants as _},
        checkbox::Checkbox,
        input::Textarea,
        radio::Radio,
    },
    prelude::*,
    *,
};
use jiff::{SignedDuration, Timestamp};
use mia_domain::Answer;

use super::{button, button::tall_button, reply::Question, reply::Reply, spoken};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, TextSize as _, theme::MOVE,
};

/// What an answer would mean is told in so many characters where answers stand side by side.
const SHORT: usize = 40;

type OnAnswer = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type OnOpen = Box<dyn Fn(&mut Window, &mut App)>;

/// Something the user has to decide, answered on the spot. The only place where seal is used
/// for a button.
#[derive(IntoElement)]
pub struct DecisionCard {
    id: ElementId,
    matter: Matter,
    asker: Option<(AnyElement, SharedString)>,
    on_open: Option<OnOpen>,
    command: Option<SharedString>,
    detail: Option<SharedString>,
    evidence: Option<AnyElement>,
    also: Vec<(SharedString, Vec<Answer>, OnAnswer)>,
    wide: bool,
    disabled: bool,
    slides_in: bool,
}

enum Matter {
    /// There are these answers and no others.
    Choice {
        question: SharedString,
        answers: Vec<Answer>,
        on_answer: OnAnswer,
    },
    Questions(Entity<Reply>),
}

impl DecisionCard {
    /// A question that takes only these answers. `on_answer` is told which of them was chosen.
    pub fn choice(
        id: impl Into<ElementId>,
        question: impl Into<SharedString>,
        answers: Vec<Answer>,
        on_answer: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        let matter = Matter::Choice {
            question: question.into(),
            answers,
            on_answer: Rc::new(on_answer),
        };
        Self::new(id, matter)
    }

    /// Questions to which the user may also write an answer. The reply says when it is given.
    pub fn questions(id: impl Into<ElementId>, reply: &Entity<Reply>) -> Self {
        Self::new(id, Matter::Questions(reply.clone()))
    }

    fn new(id: impl Into<ElementId>, matter: Matter) -> Self {
        Self {
            id: id.into(),
            matter,
            asker: None,
            on_open: None,
            command: None,
            detail: None,
            evidence: None,
            also: Vec::new(),
            wide: false,
            disabled: false,
            slides_in: false,
        }
    }

    /// Who asks, as a picture 26 pixels high, and about what. Left out where the card stands in
    /// the asker's own session.
    pub fn asker(mut self, picture: impl IntoElement, about: impl Into<SharedString>) -> Self {
        self.asker = Some((picture.into_any_element(), about.into()));
        self
    }

    /// Lets the user look at what the question is about, through the line that names the asker.
    pub fn on_open(mut self, on_open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Box::new(on_open));
        self
    }

    /// The command the user is asked to allow, shown as it will run.
    pub fn command(mut self, command: impl Into<SharedString>) -> Self {
        self.command = Some(command.into());
        self
    }

    /// What helps to decide, in words.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// What helps to decide, to look at.
    pub fn evidence(mut self, evidence: impl IntoElement) -> Self {
        self.evidence = Some(evidence.into_any_element());
        self
    }

    /// Something else that can be decided on the same occasion, with the only answers there are.
    pub fn also(
        mut self,
        about: impl Into<SharedString>,
        answers: Vec<Answer>,
        on_answer: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.also.push((about.into(), answers, Rc::new(on_answer)));
        self
    }

    /// There is more room than in a column, so answers are only as wide as they have to be.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// When the question arose. The card slides in while that is news, and not each time it comes
    /// into sight.
    pub fn since(mut self, since: Timestamp) -> Self {
        self.slides_in = Timestamp::now().duration_since(since) < SignedDuration::from_secs(1);
        self
    }

    /// Takes no answer any more, because one is on its way.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for DecisionCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette();
        let id = self.id;
        let first_question = match &self.matter {
            Matter::Choice { question, .. } => question.clone(),
            Matter::Questions(reply) => {
                let first = reply.read(cx).questions().first();
                first.map_or_else(SharedString::default, |it| {
                    it.decision.question.clone().into()
                })
            }
        };
        let asker = self
            .asker
            .map(|(picture, about)| asker(picture, about, self.on_open, cx));
        let evidence = [
            self.command.map(|it| spoken(it).code().into_any_element()),
            self.detail
                .map(|it| spoken(it).list().text_color(p.soft).into_any_element()),
            self.evidence,
        ];
        let evidence = evidence.into_iter().flatten();

        let card = div()
            .id(id.clone())
            .role(Role::Group)
            .aria_label(first_question)
            .test_support()
            .relative()
            .v_flex()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(p.seal_tint)
            .text_color(p.ink)
            .children(asker);
        let card = match self.matter {
            Matter::Choice {
                question,
                answers,
                on_answer,
            } => card
                .child(asked(question))
                .children(evidence)
                .child(quick_answers(
                    &answers,
                    None,
                    self.wide,
                    self.disabled,
                    on_answer,
                    cx,
                )),
            Matter::Questions(reply) => {
                let count = reply.read(cx).questions().len();
                let questions =
                    (0..count).map(|nth| question(&reply, nth, self.wide, self.disabled, cx));
                let send = (!reply.read(cx).is_quick()).then(|| {
                    let ready = reply.read(cx).answer(cx).is_some();
                    let give = reply.clone();
                    let disabled = self.disabled || !ready;
                    send_button(disabled, cx)
                        .self_start()
                        .on_click(move |_, _, cx| give.update(cx, |reply, cx| reply.give(cx)))
                });
                card.children(evidence).children(questions).children(send)
            }
        };
        let also = self.also.into_iter().enumerate();
        let card = card.children(also.map(|(nth, (about, answers, on_answer))| {
            div()
                .id(("also", nth))
                .v_flex()
                .gap(px(10.))
                .pt(px(10.))
                .border_t_1()
                .border_color(p.line)
                .child(spoken(about).list().text_color(p.soft))
                .child(quick_answers(
                    &answers,
                    None,
                    self.wide,
                    self.disabled,
                    on_answer,
                    cx,
                ))
        }));
        card.with_animation(
            (id, "arrival"),
            Animation::new(MOVE).with_easing(ease_out_cubic),
            move |card, progress| match self.slides_in {
                true => card.opacity(progress).top(px(-8. * (1. - progress))),
                false => card,
            },
        )
    }
}

fn asker(
    picture: AnyElement,
    about: SharedString,
    on_open: Option<OnOpen>,
    cx: &App,
) -> AnyElement {
    let p = cx.palette();
    let line = div()
        .h_flex()
        .min_w_0()
        .gap(px(8.))
        .list()
        .text_color(p.soft)
        .child(picture)
        .child(div().truncate().child(about.clone()));
    let Some(on_open) = on_open else {
        return line.into_any_element();
    };
    base::Button::new("open")
        .accessibility_label(about)
        .on_click(move |_, window, cx| on_open(window, cx))
        .keyboard_ring(cx)
        .w_full()
        .justify_between()
        .gap(px(8.))
        .rounded(px(6.))
        .hover(|line| line.bg(p.hovered(p.seal_tint)))
        .child(line)
        .child(
            Icon::new(IconName::ArrowRight)
                .size(px(14.))
                .mr(px(4.))
                .text_color(p.soft),
        )
        .into_any_element()
}

fn asked(question: SharedString) -> impl IntoElement {
    spoken(question).name().font_weight(FontWeight::MEDIUM)
}

/// One of the questions, with its answers and room for the user's own.
fn question(
    reply: &Entity<Reply>,
    nth: usize,
    wide: bool,
    disabled: bool,
    cx: &App,
) -> impl IntoElement {
    let state = reply.read(cx);
    let quick = state.is_quick();
    let Question {
        decision,
        picked,
        words,
        is_writing,
        ..
    } = &state.questions()[nth];
    let on_answer: OnAnswer = {
        let reply = reply.clone();
        Rc::new(move |answer, _, cx| reply.update(cx, |reply, cx| reply.pick(nth, answer, cx)))
    };
    let own_words = cx.language().own_words();
    let write = (!is_writing).then(|| {
        let reply = reply.clone();
        // Its icon stands under the edge of what is above it.
        button("write", own_words)
            .icon(Icon::new(IconName::Pencil).size(px(14.)))
            .ghost()
            .px(px(8.))
            .mx(px(-8.))
            .font_weight(FontWeight::NORMAL)
            .disabled(disabled)
            .on_click(move |_, window, cx| {
                reply.update(cx, |reply, cx| reply.start_writing(nth, window, cx));
            })
    });
    let answers = match (decision.answers.is_empty(), quick) {
        (true, _) => write.map(|write| div().flex().child(write)),
        (false, true) => Some(quick_answers(
            &decision.answers,
            write,
            wide,
            disabled,
            on_answer,
            cx,
        )),
        (false, false) => Some(marked_answers(
            &decision.answers,
            decision.several,
            picked,
            write,
            disabled,
            on_answer,
            cx,
        )),
    };
    let field = is_writing.then(|| {
        let field = Textarea::new(words)
            .aria_label(own_words)
            .disabled(disabled)
            .bg(cx.palette().raised)
            .name();
        let has_words = !words.read(cx).value().trim().is_empty();
        let send = (quick && has_words).then(|| {
            let reply = reply.clone();
            send_button(disabled, cx)
                .on_click(move |_, _, cx| reply.update(cx, |reply, cx| reply.give(cx)))
        });
        div()
            .flex()
            .items_end()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().child(field))
            .children(send)
    });
    div()
        .id(nth)
        .v_flex()
        .gap(px(10.))
        .child(asked(decision.question.clone().into()))
        .children(answers)
        .children(field)
}

/// Answers of which one press picks one, side by side, or below each other where they have to be
/// explained and there is no room for that beside each other.
fn quick_answers(
    answers: &[Answer],
    more: Option<Button>,
    wide: bool,
    disabled: bool,
    on_answer: OnAnswer,
    cx: &App,
) -> Div {
    let mut details = answers.iter().filter_map(|answer| answer.detail.as_ref());
    let explained = details.clone().next().is_some();
    let is_short = details.all(|detail| detail.chars().count() <= SHORT);
    let buttons = answers.iter().enumerate().map(|(nth, answer)| {
        let button = match (&answer.detail, explained) {
            (_, false) => tall_button(nth, answer.text.clone().into()),
            (detail, true) => explained_button(nth, answer, detail.as_deref(), disabled, cx),
        };
        let button = match answer.recommended {
            true if !disabled => in_seal(button, cx),
            _ => button,
        };
        let on_answer = on_answer.clone();
        button
            .disabled(disabled)
            .on_click(move |_, window, cx| on_answer(nth, window, cx))
    });
    if !explained || wide && is_short {
        return (div().flex().flex_wrap().gap(px(8.)))
            .children(buttons)
            .children(more);
    }
    let below_each_other = div().v_flex().max_w_full().gap(px(6.));
    match wide {
        // As wide as the longest one.
        true => below_each_other.self_start(),
        false => below_each_other,
    }
    .children(buttons)
    .children(more.map(|more| more.self_start()))
}

/// Answers that are picked now and given later.
fn marked_answers(
    answers: &[Answer],
    several: bool,
    picked: &BTreeSet<usize>,
    more: Option<Button>,
    disabled: bool,
    on_answer: OnAnswer,
    cx: &App,
) -> Div {
    let p = cx.palette();
    let marks = answers.iter().enumerate().map(|(nth, answer)| {
        let label = SharedString::from(answer.text.clone());
        let detail = (answer.detail.clone()).map(|detail| {
            div()
                .label()
                .text_color(p.soft)
                .child(SharedString::from(detail))
        });
        let on_answer = on_answer.clone();
        let on_click = move |_: &bool, window: &mut Window, cx: &mut App| {
            on_answer(nth, window, cx);
        };
        let checked = picked.contains(&nth);
        match several {
            true => Checkbox::new(nth)
                .label(label)
                .checked(checked)
                .disabled(disabled)
                .on_click(on_click)
                .children(detail)
                .into_any_element(),
            false => Radio::new(nth)
                .label(label)
                .checked(checked)
                .disabled(disabled)
                .on_click(on_click)
                .children(detail)
                .into_any_element(),
        }
    });
    (div().v_flex().gap(px(10.)))
        .children(marks)
        .children(more.map(|more| more.self_start()))
}

/// A button that also says what the answer would mean.
fn explained_button(
    nth: usize,
    answer: &Answer,
    detail: Option<&str>,
    disabled: bool,
    cx: &App,
) -> Button {
    let text = SharedString::from(answer.text.clone());
    let detail = detail.map(|detail| SharedString::from(detail.to_owned()));
    let name = match &detail {
        Some(detail) => format!("{text}, {detail}").into(),
        None => text.clone(),
    };
    let color = match answer.recommended {
        true if !disabled => cx.palette().on_seal,
        _ => cx.palette().soft,
    };
    let content = div()
        .v_flex()
        .w_full()
        .min_w_0()
        .py(px(6.))
        .gap(px(2.))
        .whitespace_normal()
        .child(text)
        .children(detail.map(|it| {
            let detail = div().label().font_weight(FontWeight::NORMAL);
            detail.text_color(color).child(it)
        }));
    button::shaped(Button::new(nth).accessibility_label(name))
        .child(content)
        .h_auto()
        .max_w_full()
        .justify_start()
}

/// Gives the answer. It is in seal only when there is one to give.
fn send_button(disabled: bool, cx: &App) -> Button {
    let button = button("send", cx.language().pick("Answer", "回答"));
    match disabled {
        true => button.disabled(true),
        false => in_seal(button, cx),
    }
}

fn in_seal(button: Button, cx: &App) -> Button {
    let p = cx.palette();
    let colors = ButtonCustomVariant::new(cx)
        .foreground(p.on_seal.into())
        .hover(p.hovered(p.seal).into())
        .active(p.pressed(p.seal).into());
    button.custom(colors).bg(p.seal).border_color(p.seal)
}
