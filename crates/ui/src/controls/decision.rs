use std::{collections::BTreeSet, rc::Rc};

use gpui_kit::{
    base,
    component::{
        Disableable as _, StyledExt as _,
        animation::ease_out_cubic,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        radio::Radio,
    },
    prelude::*,
    *,
};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{Answer, Decision, Portrait};

use super::{
    button, button::tall_button, icon_button, pictured_chip, reply::Question, reply::Reply, spoken,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Banner, Called, Drawn as _, Icon, KeyboardRing as _,
    PLAIN, Sign, Stands, Surfaces as _, TextSize as _, Tones, pt, radius, sign, theme::MOVE,
    words_field::WordsField,
};

/// What an answer would mean is told in so many characters where answers stand side by side.
const SHORT: usize = 40;

type OnAnswer = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type OnOpen = Box<dyn Fn(&mut Window, &mut App)>;

/// Something the user has to decide, answered on the spot.
#[derive(IntoElement)]
pub struct DecisionCard {
    id: ElementId,
    matter: Matter,
    head: Option<Head>,
    on_open: Option<OnOpen>,
    command: Option<SharedString>,
    detail: Option<SharedString>,
    evidence: Option<AnyElement>,
    also: Vec<(SharedString, Vec<Answer>, OnAnswer)>,
    setting: Option<AnyElement>,
    wide: bool,
    bare: bool,
    above_field: bool,
    numbered: bool,
    disabled: bool,
    slides_in: bool,
}

/// What stands above the question.
enum Head {
    /// Who asks and about what, in the colours of a bot if it is one.
    Asker {
        portrait: Option<Portrait>,
        name: Called,
        about: Option<SharedString>,
    },
    /// What it is about, where it is clear who asks.
    About(SharedString),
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
            head: None,
            on_open: None,
            command: None,
            detail: None,
            evidence: None,
            also: Vec::new(),
            setting: None,
            wide: false,
            bare: false,
            above_field: false,
            numbered: false,
            disabled: false,
            slides_in: false,
        }
    }

    /// Who asks and about what. A bot has its banner at the top of the card. Left out where the card
    /// stands in the asker's own session.
    pub fn asker(
        mut self,
        portrait: Option<Portrait>,
        name: impl Into<Called>,
        about: Option<SharedString>,
    ) -> Self {
        let name = name.into();
        self.head = Some(Head::Asker {
            portrait,
            name,
            about,
        });
        self
    }

    /// What it is about, where everything around belongs to the one who asks.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.head = Some(Head::About(about.into()));
        self
    }

    /// Lies in a card already, which says who asks.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self.head = None;
        self
    }

    /// Stands right above the field of the conversation, which takes the user's own words.
    pub fn above_field(mut self) -> Self {
        self.above_field = true;
        self
    }

    /// Lets the user look at what the question is about, through what stands above it.
    pub fn on_open(mut self, on_open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Box::new(on_open));
        self
    }

    /// The command the user is asked to allow, shown as it will run.
    pub fn command(mut self, command: impl Into<SharedString>) -> Self {
        self.command = Some(command.into());
        self
    }

    /// What helps to decide, in words, if there are any.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into()).filter(|it| !it.trim().is_empty());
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

    /// What the user can change so that such a question does not come again. It is no answer, so it
    /// stands apart from them.
    pub fn setting(mut self, setting: Option<AnyElement>) -> Self {
        self.setting = setting;
        self
    }

    /// There is more room than in a column, so answers are only as wide as they have to be.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    /// Each answer carries the number that gives it together with Alt.
    pub fn numbered(mut self) -> Self {
        self.numbered = true;
        self
    }

    /// When the question arose. The card slides in while that is news, and not each time it comes
    /// into sight.
    pub fn since(mut self, since: Timestamp, now: Timestamp) -> Self {
        self.slides_in = now.duration_since(since) < SignedDuration::from_secs(1);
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
        let head = self.head.map(|head| head.drawn(self.on_open, cx));
        let detail = self
            .detail
            .map(|it| below(pt(2.)).child(spoken(it).list().text_color(p.soft)));
        let command = self.command.map(|it| {
            let command = div()
                .id("command-well")
                .max_h(pt(180.))
                .overflow_y_scroll()
                .well(cx)
                .px(pt(11.))
                .py(pt(8.));
            below(pt(10.)).child(command.child(spoken(it).code()))
        });
        let evidence = self.evidence.map(|it| below(pt(10.)).child(it));
        // In a card that is higher than this, the answers stand at its lower edge.
        let evidence = div()
            .id("decision-evidence")
            .v_flex()
            .min_h_0()
            .flex_grow(1.)
            .overflow_y_scroll()
            .children(detail)
            .children(command)
            .children(evidence);

        let body = div().v_flex().min_h_0().flex_grow(1.);
        let body = match self.bare {
            true => body,
            false => body.px(pt(16.)).pt(pt(14.)).pb(pt(16.)),
        };
        let mut number = self.numbered.then_some(1);
        let body = match self.matter {
            Matter::Choice {
                question,
                answers,
                on_answer,
            } => {
                let answers = quick_answers(
                    &answers,
                    number,
                    None,
                    self.wide,
                    self.disabled,
                    on_answer,
                    cx,
                );
                body.child(div().flex_none().child(asked(question, cx)))
                    .child(evidence)
                    .child(below(pt(12.)).flex_none().child(answers))
                    .children(self.setting.map(|it| {
                        below(pt(8.))
                            .pl(pt(15.))
                            .flex_none()
                            .items_start()
                            .child(it)
                    }))
            }
            Matter::Questions(reply) => {
                let count = reply.read(cx).questions().len();
                let mut evidence = Some(evidence);
                let questions = (0..count).map(|nth| {
                    let evidence = evidence.take();
                    let first = number;
                    let count = reply.read(cx).questions()[nth].decision.answers.len();
                    number = first.map(|first| first + count);
                    let place = QuestionPlace {
                        first,
                        wide: self.wide,
                        above_field: self.above_field,
                        disabled: self.disabled,
                    };
                    question(&reply, nth, evidence, place, cx)
                });
                let questions: Vec<_> = questions.collect();
                let send = (!reply.read(cx).is_quick()).then(|| {
                    let ready = reply.read(cx).answer(cx).is_some();
                    let give = reply.clone();
                    let send = send_button(self.disabled || !ready, cx);
                    let give = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        give.update(cx, |reply, cx| reply.give(cx));
                    };
                    below(pt(14.))
                        .flex_none()
                        .child(send.self_start().on_click(give))
                });
                let questions = div()
                    .id("decision-questions")
                    .v_flex()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(pt(16.))
                    .children(questions);
                body.child(questions.flex_grow(1.)).children(send)
            }
        };
        let also = self.also.into_iter().enumerate();
        let body = body.children(also.map(|(nth, (about, answers, on_answer))| {
            below(pt(12.))
                .id(("also", nth))
                .flex_none()
                .v_flex()
                .gap(pt(8.))
                .mt(pt(14.))
                .border_t_1()
                .border_color(p.line)
                .child(spoken(about).list().text_color(p.soft))
                .child(quick_answers(
                    &answers,
                    None,
                    None,
                    self.wide,
                    self.disabled,
                    on_answer,
                    cx,
                ))
        }));
        div()
            .id(id.clone())
            .role(Role::Group)
            .aria_label(first_question)
            .test_support()
            .relative()
            .v_flex()
            .min_h_0()
            .map(|it| match self.bare {
                true => it.flex_grow(1.),
                false => it.card(cx),
            })
            .text_color(p.ink)
            .children(head)
            .child(body)
            .with_animation(
                (id, "arrival"),
                Animation::new(MOVE).with_easing(ease_out_cubic),
                move |card, progress| match self.slides_in {
                    true => card.opacity(progress).top(pt(6. * (1. - progress))),
                    false => card,
                },
            )
    }
}

impl Head {
    fn drawn(self, on_open: Option<OnOpen>, cx: &App) -> AnyElement {
        let p = cx.palette();
        let opens = on_open.is_some();
        let arrow = || opens.then(|| Icon::Open.regular().flex_none());
        let (spoken, drawn) = match self {
            Self::About(about) => {
                let line = div()
                    .h_flex()
                    .justify_between()
                    .gap(pt(8.))
                    .pl(pt(16.))
                    .pr(pt(12.))
                    .pt(pt(10.))
                    .second()
                    .text_color(p.faint)
                    .child(div().min_w_0().truncate().child(about.clone()))
                    .children(arrow());
                (about, line.into_any_element())
            }
            Self::Asker {
                portrait,
                name,
                about,
            } => {
                let who = name.spoken();
                let spoken = match &about {
                    Some(about) => format!("{who}  ·  {about}").into(),
                    None => who.into(),
                };
                let words = |soft: Rgba| {
                    let about = about.map(|about| {
                        let about = div().min_w_0().ml(pt(8.)).truncate().child(about);
                        about.detail().font_weight(PLAIN).text_color(soft)
                    });
                    name.drawn(soft).flex_1().title().children(about)
                };
                let drawn = match portrait {
                    Some(portrait) => {
                        let soft = Tones::of(portrait.tones(), p).soft_on_banner();
                        Banner::new(portrait, pt(48.), Stands::Left)
                            .tops_card()
                            .child(words(soft))
                            .children(arrow())
                            .into_any_element()
                    }
                    None => div()
                        .h_flex()
                        .w_full()
                        .h(pt(40.))
                        .px(pt(16.))
                        .gap(pt(8.))
                        .rounded_t(radius::CARD)
                        .bg(p.quiet)
                        .child(Icon::Chat.regular().flex_none())
                        .child(words(p.soft))
                        .children(arrow())
                        .into_any_element(),
                };
                (spoken, drawn)
            }
        };
        let Some(on_open) = on_open else {
            return div()
                .id("head")
                .role(Role::Label)
                .aria_label(spoken)
                .test_support()
                .child(drawn)
                .into_any_element();
        };
        base::Button::new("open")
            .accessibility_label(spoken)
            .on_click(move |_, window, cx| on_open(window, cx))
            .keyboard_ring(cx)
            .w_full()
            .items_stretch()
            .text_left()
            .child(div().flex_1().min_w_0().child(drawn))
            .into_any_element()
    }
}

fn asked(question: SharedString, cx: &App) -> impl IntoElement {
    let needs_you = sign(Sign::NeedsYou, pt(15.), cx);
    div()
        .flex()
        .gap(pt(8.))
        .child(div().flex_none().pt(pt(3.)).child(needs_you))
        .child(div().min_w_0().child(spoken(question).title()))
}

/// Something that belongs to a question, below its words and not below its sign.
fn below(gap: Rems) -> Div {
    div().v_flex().pl(pt(23.)).pt(gap)
}

#[derive(Clone, Copy)]
struct QuestionPlace {
    first: Option<usize>,
    wide: bool,
    above_field: bool,
    disabled: bool,
}

/// One of the questions, with its answers and room for the user's own.
fn question(
    reply: &Entity<Reply>,
    nth: usize,
    evidence: Option<Stateful<Div>>,
    place: QuestionPlace,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let QuestionPlace {
        first,
        wide,
        above_field,
        disabled,
    } = place;
    let words = reply.read(cx).questions()[nth].words.clone();
    let pictures = WordsField::pictures(&words, cx);
    let state = reply.read(cx);
    let quick = state.is_quick();
    let Question {
        decision,
        picked,
        is_writing,
        ..
    } = &state.questions()[nth];
    let on_answer: OnAnswer = {
        let reply = reply.clone();
        Rc::new(move |answer, _, cx| reply.update(cx, |reply, cx| reply.pick(nth, answer, cx)))
    };
    let l = cx.language();
    let own_words = l.in_your_own_words();
    let write = (!above_field && !is_writing).then(|| {
        let reply = reply.clone();
        let control = match quick {
            true => icon_button(("write", nth), Icon::Chat, own_words),
            false => pictured_chip(
                ("write", nth),
                Some(Icon::Chat.regular()),
                l.in_your_own_words_more(),
                cx,
            ),
        };
        control.disabled(disabled).on_click(move |_, window, cx| {
            reply.update(cx, |reply, cx| reply.start_writing(nth, window, cx));
        })
    });
    let answers = match (decision.answers.is_empty(), quick) {
        (true, _) => write.map(|write| div().flex().child(write)),
        (false, true) => Some(quick_answers(
            &decision.answers,
            first,
            write,
            wide,
            disabled,
            on_answer,
            cx,
        )),
        (false, false) => Some(marked_answers(
            decision, first, picked, write, disabled, on_answer, cx,
        )),
    };
    let field = if above_field {
        let said = words.read(cx).said(cx);
        (*is_writing && !said.is_empty()).then(|| {
            let l = cx.language();
            let reply = reply.clone();
            let take_back = icon_button("take-back", Icon::Close, l.take_back())
                .disabled(disabled)
                .on_click(move |_, window, cx| {
                    reply.update(cx, |reply, cx| reply.clear_written(nth, window, cx));
                });
            div()
                .h_flex()
                .max_w_full()
                .gap(pt(4.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .list()
                        .child(spoken(l.words(&said))),
                )
                .child(take_back.flex_none())
        })
    } else {
        is_writing.then(|| {
            let field = WordsField::text(&words, cx)
                .aria_label(own_words)
                .disabled(disabled)
                .bg(cx.palette().card)
                .list();
            let has_words = !words.read(cx).is_empty(cx);
            let send = (quick && has_words).then(|| {
                let reply = reply.clone();
                send_button(disabled, cx)
                    .on_click(move |_, _, cx| reply.update(cx, |reply, cx| reply.give(cx)))
            });
            let row = div()
                .flex()
                .items_end()
                .gap(pt(6.))
                .child(div().flex_1().min_w_0().child(field))
                .children(send);
            div().v_flex().gap(pt(8.)).children(pictures).child(row)
        })
    };
    div()
        .id(nth)
        .v_flex()
        .min_h_0()
        .flex_grow(1.)
        .child(
            div()
                .flex_none()
                .child(asked(decision.question.clone().into(), cx)),
        )
        .children(evidence)
        .children(answers.map(|it| below(pt(12.)).flex_none().child(it)))
        .children(field.map(|it| below(pt(10.)).flex_none().child(it)))
}

/// The number that gives an answer together with Alt. There are nine such keys.
fn number(first: Option<usize>, nth: usize) -> Option<Div> {
    let number = first? + nth;
    let shown = || {
        let text: SharedString = match cfg!(target_os = "macos") {
            true => format!("⌥{number}").into(),
            false => format!("Alt {number}").into(),
        };
        div()
            .flex_none()
            .second()
            .tabular()
            .opacity(0.65)
            .child(spoken(text))
    };
    (number <= 9).then(shown)
}

/// Answers of which one press picks one, side by side, or below each other where they have to be
/// explained and there is no room for that beside each other.
fn quick_answers(
    answers: &[Answer],
    first: Option<usize>,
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
            (_, false) => tall_button(nth, answer.text.clone().into()).children(number(first, nth)),
            (detail, true) => {
                let detail = detail.as_deref();
                explained_button(nth, answer, detail, disabled, cx).children(number(first, nth))
            }
        };
        let button = match answer.recommended {
            true if !disabled => button.primary(),
            _ => button,
        };
        let on_answer = on_answer.clone();
        button
            .disabled(disabled)
            .on_click(move |_, window, cx| on_answer(nth, window, cx))
    });
    if !explained || wide && is_short {
        return (div().flex().flex_wrap().gap(pt(6.)))
            .children(buttons)
            .children(more);
    }
    let below_each_other = div().v_flex().max_w_full().gap(pt(6.));
    match wide {
        // As wide as the longest one.
        true => below_each_other.self_start(),
        false => below_each_other,
    }
    .children(buttons)
    .children(more.map(|more| more.self_start()))
}

/// The words beside a mark are made as wide as mark and words together. This keeps them within
/// the card.
const BESIDE_MARK: Rems = pt(24.);

/// Answers that are picked now and given later.
fn marked_answers(
    decision: &Decision,
    first: Option<usize>,
    picked: &BTreeSet<usize>,
    more: Option<Button>,
    disabled: bool,
    on_answer: OnAnswer,
    cx: &App,
) -> Div {
    let p = cx.palette();
    let marks = decision.answers.iter().enumerate().map(|(nth, answer)| {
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
        let mark = match decision.several {
            true => Checkbox::new(nth)
                .pr(BESIDE_MARK)
                .label(label)
                .checked(checked)
                .disabled(disabled)
                .on_click(on_click)
                .children(detail)
                .into_any_element(),
            false => Radio::new(nth)
                .pr(BESIDE_MARK)
                .label(label)
                .checked(checked)
                .disabled(disabled)
                .on_click(on_click)
                .children(detail)
                .into_any_element(),
        };
        div()
            .flex()
            .justify_between()
            .gap(pt(8.))
            .child(div().min_w_0().child(mark))
            .children(number(first, nth).map(|number| number.pt(pt(2.))))
    });
    (div().v_flex().max_w_full().gap(pt(8.)))
        // As wide as the longest one, so that the numbers stand below each other near by.
        .when(first.is_some(), |it| it.self_start())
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
        true if !disabled => cx.palette().main.on,
        _ => cx.palette().soft,
    };
    let content = div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .py(pt(6.))
        .gap(pt(2.))
        .whitespace_normal()
        .child(text)
        .children(detail.map(|it| {
            let detail = div().label().font_weight(PLAIN);
            detail.text_color(color).child(it)
        }));
    button::shaped(Button::new(nth).accessibility_label(name))
        .child(content)
        .h_auto()
        .max_w_full()
        .justify_start()
}

/// Gives the answer. It is the main button only when there is one to give.
fn send_button(disabled: bool, cx: &App) -> Button {
    let button = button("send", cx.language().answer());
    match disabled {
        true => button.disabled(true),
        false => button.primary(),
    }
}
