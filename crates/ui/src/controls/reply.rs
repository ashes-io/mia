//! What the user is about to answer.

use std::collections::BTreeSet;

use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Subscription, Window,
    component::input::{InputEvent, TextareaState},
};
use mia_domain::Decision;

use crate::ActiveLanguage as _;

/// Some questions, and what the user has picked and written so far. A
/// [`DecisionCard`](super::DecisionCard) shows them. Whoever asks keeps this, so that nothing is
/// lost while the card is out of sight, and is told once the answer is given.
pub struct Reply {
    questions: Vec<Question>,
}

pub(super) struct Question {
    pub decision: Decision,
    pub picked: BTreeSet<usize>,
    /// The user's own words. There from the start, but out of the way until they are wanted.
    pub words: Entity<TextareaState>,
    pub is_writing: bool,
    _changes: Subscription,
}

/// The answer: for each question in turn, what was picked or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replied(pub Vec<Vec<String>>);

impl EventEmitter<Replied> for Reply {}

impl Reply {
    pub fn new(decisions: Vec<Decision>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let question = |(nth, decision): (usize, Decision)| {
            let words = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 8)
                    .submit_on_enter(true)
                    .placeholder(cx.language().in_your_own_words())
            });
            let changes = cx.subscribe(&words, move |reply, _, event, cx| match event {
                InputEvent::Change => reply.write(nth, cx),
                InputEvent::PressEnter { shift: false, .. } => reply.give(cx),
                _ => {}
            });
            Question {
                // For changes there are always answers on the card, from mia.
                is_writing: decision.answers.is_empty() && decision.changes_of.is_none(),
                decision,
                picked: BTreeSet::new(),
                words,
                _changes: changes,
            }
        };
        Self {
            questions: decisions.into_iter().enumerate().map(question).collect(),
        }
    }

    /// Whether these are the questions.
    pub fn is_to(&self, decisions: &[Decision]) -> bool {
        self.questions.iter().map(|it| &it.decision).eq(decisions)
    }

    pub(super) fn questions(&self) -> &[Question] {
        &self.questions
    }

    /// Whether picking an answer is all there is to do.
    pub(super) fn is_quick(&self) -> bool {
        matches!(&self.questions[..], [one] if !one.decision.several)
    }

    pub(super) fn pick(&mut self, question: usize, answer: usize, cx: &mut Context<Self>) {
        let quick = self.is_quick();
        let question = &mut self.questions[question];
        if question.decision.several {
            if !question.picked.remove(&answer) {
                question.picked.insert(answer);
            }
        } else {
            question.picked = [answer].into();
            question.is_writing = false;
        }
        match quick {
            true => self.give(cx),
            false => cx.notify(),
        }
    }

    /// Picks an answer by its number, which goes on from one question to the next.
    pub fn pick_by_number(&mut self, mut number: usize, cx: &mut Context<Self>) {
        for question in 0..self.questions.len() {
            let count = self.questions[question].decision.answers.len();
            if (1..=count).contains(&number) {
                return self.pick(question, number - 1, cx);
            }
            number = number.saturating_sub(count);
        }
    }

    /// Lets the user answer in their own words.
    pub(super) fn start_writing(
        &mut self,
        question: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let question = &mut self.questions[question];
        question.is_writing = true;
        if !question.decision.several {
            question.picked.clear();
        }
        question
            .words
            .update(cx, |words, cx| words.focus(window, cx));
        cx.notify();
    }

    fn write(&mut self, question: usize, cx: &mut Context<Self>) {
        let question = &mut self.questions[question];
        if !question.decision.several && !question.words.read(cx).value().trim().is_empty() {
            question.picked.clear();
        }
        cx.notify();
    }

    /// The answer, once nothing is missing.
    pub(super) fn answer(&self, cx: &gpui_kit::App) -> Option<Replied> {
        let answers = self.questions.iter().map(|question| {
            let answers = &question.decision.answers;
            let picked = question.picked.iter().map(|nth| answers[*nth].text.clone());
            let words = question.words.read(cx).value();
            let words = Some(words.trim()).filter(|it| question.is_writing && !it.is_empty());
            let all: Vec<_> = picked.chain(words.map(str::to_owned)).collect();
            (!all.is_empty()).then_some(all)
        });
        answers.collect::<Option<_>>().map(Replied)
    }

    /// Answers, unless something is missing.
    pub(super) fn give(&mut self, cx: &mut Context<Self>) {
        if let Some(answer) = self.answer(cx) {
            cx.emit(answer);
        }
    }
}
