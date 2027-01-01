//! What the user is about to answer.

use std::{collections::BTreeSet, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, Subscription, Window,
};
use mia_domain::{Decision, Refused, Words};

use crate::{
    Host,
    words_field::{WordsField, Wrote},
};

/// How many lines a field shows before it scrolls.
const LINES: usize = 8;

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
    pub words: Entity<WordsField>,
    pub is_writing: bool,
    _changes: [Subscription; 2],
}

/// What comes of a [`Reply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replied {
    /// For each question in turn, what was picked or written.
    Answers(Vec<Vec<Words>>),
    /// This cannot be shown with the answer.
    Refused(Refused),
}

impl EventEmitter<Replied> for Reply {}

impl Reply {
    pub fn new(
        decisions: Vec<Decision>,
        host: &Rc<dyn Host>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let question = |(nth, decision): (usize, Decision)| {
            let words = cx.new(|cx| {
                WordsField::with_hint(LINES, |l| l.in_your_own_words(), host, window, cx)
            });
            let changes = cx.subscribe(&words, move |reply, _, event, cx| match event {
                Wrote::Change => reply.write(nth, cx),
                Wrote::Go { .. } => reply.give(cx),
                Wrote::Refused(refused) => cx.emit(Replied::Refused(refused.clone())),
                Wrote::Wants(_) => {}
            });
            let looks = cx.observe(&words, |_, _, cx| cx.notify());
            Question {
                // For changes there are always answers on the card, from mia.
                is_writing: decision.answers.is_empty() && decision.changes_of.is_none(),
                decision,
                picked: BTreeSet::new(),
                words,
                _changes: [changes, looks],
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

    /// Whether the question that takes the user's next words also offers choices of its own.
    pub fn has_choices(&self, cx: &App) -> bool {
        let Some(nth) = self.target(cx) else {
            return false;
        };
        let decision = &self.questions[nth].decision;
        !decision.answers.is_empty() || decision.changes_of.is_some()
    }

    fn has_answer(question: &Question, cx: &App) -> bool {
        !question.picked.is_empty()
            || (question.is_writing && !question.words.read(cx).is_empty(cx))
    }

    fn target(&self, cx: &App) -> Option<usize> {
        if self.questions.is_empty() {
            return None;
        }
        Some(
            self.questions
                .iter()
                .position(|question| !Self::has_answer(question, cx))
                .unwrap_or(self.questions.len() - 1),
        )
    }

    /// Gives `words` to the first unanswered question, or to the last when every question has an
    /// answer already, and returns the complete answers once nothing is missing.
    pub fn say(
        &mut self,
        words: Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(usize, Option<Vec<Vec<Words>>>)> {
        let nth = self.target(cx)?;
        let question = &mut self.questions[nth];
        if !question.decision.several {
            question.picked.clear();
        }
        question.is_writing = true;
        question
            .words
            .update(cx, |field, cx| field.write(words, window, cx));
        cx.notify();
        let answers = match self.answer(cx) {
            Some(Replied::Answers(answers)) => Some(answers),
            _ => None,
        };
        Some((nth, answers))
    }

    /// Takes back what was written for `nth`.
    pub fn clear_written(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(question) = self.questions.get_mut(nth) {
            question.is_writing =
                question.decision.answers.is_empty() && question.decision.changes_of.is_none();
            question
                .words
                .update(cx, |field, cx| field.write(Words::default(), window, cx));
            cx.notify();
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
        window.focus(&question.words.focus_handle(cx), cx);
        cx.notify();
    }

    fn write(&mut self, question: usize, cx: &mut Context<Self>) {
        let question = &mut self.questions[question];
        if !question.decision.several && !question.words.read(cx).is_empty(cx) {
            question.picked.clear();
        }
        cx.notify();
    }

    /// The answer, once nothing is missing.
    pub(super) fn answer(&self, cx: &App) -> Option<Replied> {
        let answers = self.questions.iter().map(|question| {
            let answers = &question.decision.answers;
            let picked = question.picked.iter();
            let picked = picked.map(|nth| answers[*nth].text.clone().into());
            let words = Some(question.words.read(cx).said(cx));
            let words = words.filter(|it| question.is_writing && !it.is_empty());
            let all: Vec<_> = picked.chain(words).collect();
            (!all.is_empty()).then_some(all)
        });
        answers.collect::<Option<_>>().map(Replied::Answers)
    }

    /// Answers, unless something is missing. A picture that is still to come is waited for.
    pub(super) fn give(&mut self, cx: &mut Context<Self>) {
        let mut written = self.questions.iter().filter(|it| it.is_writing);
        if let Some(waits) = written.find(|it| it.words.read(cx).is_waiting()) {
            waits.words.update(cx, |words, cx| words.go(false, cx));
        } else if let Some(answer) = self.answer(cx) {
            cx.emit(answer);
        }
    }
}
