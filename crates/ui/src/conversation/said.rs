//! What the user, other bots and automations say, and how the user has answered.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::{Timestamp, tz::TimeZone};
use mia_domain::{
    Act, Detail, Entry, EventKind, Fate, GitHubEvent, Kind, Message, MessageId, Passage, Response,
    Subject, Verdict, Words, title_of,
};

use super::{
    Conversation, TextOf,
    acts::Acts,
    bar::{Bar, SAID},
    find::Part,
    links::with_links_and_mentions,
    prose::Flow,
    rows::Step,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Called, Icon, Language, STRONG, TextSize as _, Tones,
    album::shown_pictures,
    button,
    closeup::Place,
    mission::begun,
    portrait, pt, radius, spoken,
    window::{entries, words::joined},
};

/// So much of what the user says is shown before they ask for the rest. They know it, and are
/// here for what came of it.
const LINES: usize = 12;
const CHARACTERS: usize = 1200;

impl Conversation {
    pub(super) fn entry(&mut self, place: Place, cx: &mut Context<Self>) -> AnyElement {
        let closeup = self.closeup.clone();
        let Some(event) = closeup.read(cx).event(place).cloned() else {
            return div().into_any_element();
        };
        match event.entry {
            Entry::User(words) => self.users_words(place, &words, cx),
            Entry::Messages(messages) => {
                let messages: Vec<_> = (messages.into_iter())
                    .map(|message| self.message(place, message, cx))
                    .collect();
                div().v_flex().children(messages).into_any_element()
            }
            Entry::Woken {
                automation,
                instructions,
                events,
            } => self.woken(place, event.at, automation, &instructions, &events, cx),
            Entry::Passage(Passage::Text(text)) => self.passage(TextOf::Entry(place), &text, cx),
            Entry::Answered { inquiry, response } => {
                self.answer(place, &inquiry.subject, &response, cx)
            }
            Entry::Notice(notice) => self.notice(place, &notice, cx),
            Entry::Ended { outcome, .. } => self.ended(place, &outcome, cx),
            Entry::Act(act) => self.mission(place, &act, cx),
            // These are steps.
            Entry::Passage(Passage::Reasoning(_)) | Entry::Tool { .. } => div().into_any_element(),
        }
    }

    /// The card of a mission that the bot has proposed or begun. Of one that was given up, or that
    /// is no longer there, a line is left.
    fn mission(&mut self, place: Place, act: &Act, cx: &mut Context<Self>) -> AnyElement {
        let (Act::Proposed(id, _) | Act::Began(id)) = *act else {
            // The others are steps.
            return div().into_any_element();
        };
        let waiting = self.proposal.as_ref().filter(|(it, _)| *it == id);
        let card = match waiting {
            Some((_, card)) => Some(card.clone().into_any_element()),
            None => begun(id, &self.desk, cx).map(IntoElement::into_any_element),
        };
        if let Some(card) = card {
            return div().py(pt(8.)).child(card).into_any_element();
        }
        let line = Acts::new(place, act, cx.language(), self.desk.read(cx).workbench());
        self.acts(line, cx)
    }

    /// At the right in the colour of the bot, letter by letter as it was typed.
    fn users_words(&mut self, place: Place, said: &Words, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let text = &said.text;
        let beginning = beginning(text);
        let is_long = beginning.len() < text.len();
        let is_whole = !is_long || self.unabridged.contains(&Step::Entry(place));
        let shown = if is_whole { text } else { beginning };
        // Whatever the agent does after that is a better sign.
        let is_last = self
            .closeup
            .read(cx)
            .events()
            .next_back()
            .map(|(last, _)| last)
            == Some(place);
        let words = self.found_text("words", shown, 0, place, Part::Words, cx);
        let has_marks = !self.marks(place, Part::Words).is_empty();
        let mentions = self.mentions(shown, cx);
        let desk = self.desk.clone();
        let words = with_links_and_mentions(
            shown,
            words,
            has_marks,
            mentions,
            move |session, event, window, cx| {
                (entries::opens(&desk, session.into()))(event, window, cx);
            },
        );
        let words = (!text.is_empty()).then_some(words);
        let pictures = shown_pictures(&self.album, said, cx);
        let mode_badge = said.wish.map(|wish| {
            let p = cx.palette();
            spoken(l.formation(wish.formation))
                .px(pt(7.))
                .py(pt(1.))
                .rounded(radius::CONTROL)
                .bg(p.quiet)
                .label()
                .text_color(p.soft)
        });
        let read = is_last.then(|| spoken(l.was_read()).label().text_color(cx.palette().faint));
        div()
            .id("user")
            .role(Role::Group)
            .aria_label(l.you_said(&l.words(said)))
            .test_support()
            .group(SAID)
            .v_flex()
            .items_end()
            .gap(pt(3.))
            .py(pt(6.))
            .child(
                div()
                    .flex()
                    .w_full()
                    .justify_end()
                    .items_end()
                    .gap(pt(6.))
                    .children(words.is_some().then(|| self.bar(text, cx)))
                    .child(
                        bubble(self.tones(cx), cx)
                            .children(pictures)
                            .children(words),
                    ),
            )
            .children(mode_badge)
            .children(is_long.then(|| self.rest(Step::Entry(place), is_whole, cx)))
            .children(read)
            .into_any_element()
    }

    /// The colours of the member or bot whose session this is.
    pub(super) fn tones(&self, cx: &App) -> Option<Tones> {
        let session = self.state(cx)?;
        let whose = session.portrait.or_else(|| {
            let party = session.speaks_for()?;
            self.desk.read(cx).workbench().portrait_of(party)
        })?;
        Some(Tones::of(whose.tones(), cx.palette()))
    }

    pub(super) fn bar(&self, text: &str, cx: &mut Context<Self>) -> Bar {
        let text = SharedString::from(text.to_owned());
        let (conversation, quoted) = (cx.weak_entity(), text.clone());
        Bar::new(text).on_quote(move |window, cx| {
            let quote = |this: &mut Self, cx: &mut Context<Self>| {
                (this.composer).update(cx, |composer, cx| composer.quote(&quoted, window, cx));
            };
            conversation.update(cx, quote).ok();
        })
    }

    /// Shows the rest of something long, or puts it away again.
    pub(super) fn rest(
        &self,
        of: Step,
        is_whole: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let l = cx.language();
        let label = match is_whole {
            false => l.show_all(),
            true => l.show_less(),
        };
        use gpui_kit::component::button::ButtonVariants as _;
        button("rest", label)
            .ghost()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.unabridged.remove(&of) {
                    this.unabridged.insert(of.clone());
                }
                this.scroller
                    .update(cx, |scroller, cx| scroller.remeasure(cx));
                cx.notify();
            }))
    }

    /// Beside the portrait of whoever sent it.
    fn message(&mut self, place: Place, id: MessageId, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(message) = workbench.message(id) else {
            let gone = l.message_is_lost();
            let gone = spoken(gone).list().text_color(p.faint).py(pt(6.));
            return gone.into_any_element();
        };
        let picture = match workbench.portrait_of(message.from) {
            Some(whose) => portrait(whose, SPEAKS).into_any_element(),
            None => pictured(Icon::Agent, cx),
        };
        let from = Called::party(message.from, &workbench, l);
        let how = l.message(message);
        let head = said_by(from, how, message.sent_at, self.desk.read(cx).now(), cx);
        let words = div().reading().child(self.prose(
            TextOf::Message(place, id),
            &message.text,
            Flow::Still,
            cx,
        ));
        speaker(
            ("message", id.0),
            format!("{} {how}", l.party(message.from, &workbench)),
            picture,
            head,
        )
        .child(words)
        .child(self.floating_bar(&message.text, cx))
        .into_any_element()
    }

    /// The bar over the upper right corner of something without a ground of its own.
    pub(super) fn floating_bar(
        &self,
        text: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let bar = div().absolute().top(pt(-6.)).right_0();
        bar.child(self.bar(text, cx))
    }

    /// What an automation has woken the bot for, and what has happened on GitHub.
    fn woken(
        &mut self,
        place: Place,
        at: Timestamp,
        automation: String,
        instructions: &str,
        events: &[GitHubEvent],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let beginning = beginning(instructions);
        let is_long = beginning.len() < instructions.len();
        let is_whole = !is_long || self.unabridged.contains(&Step::Entry(place));
        let shown = if is_whole { instructions } else { beginning };
        let prose = self.prose(TextOf::Entry(place), shown, Flow::Still, cx);
        let events = events.iter().enumerate().map(|(nth, event)| {
            let what = l.happened(event);
            let title = self.found_text("title", &event.title, 0, place, Part::Happened(nth), cx);
            div()
                .id(nth)
                .role(Role::Label)
                .aria_label(format!("#{} {}, {what}", event.number, event.title))
                .test_support()
                .list()
                .child(title)
                .child(
                    div()
                        .second()
                        .text_color(p.faint)
                        .child(format!("#{}  ·  {what}", event.number)),
                )
        });
        let events: Vec<_> = events.collect();
        let id = ("woken", place.unsigned_abs());
        let how = l.wakes_the_bot();
        // One without a name of its own is called after what it says below.
        let automation = match title_of(instructions) == Some(automation.clone()) {
            true => l.an_automation().to_owned(),
            false => automation,
        };
        let picture = pictured(Icon::Automations, cx);
        let words = format!("{automation} {how}");
        let head = said_by(automation, how, at, self.desk.read(cx).now(), cx);
        speaker(id, words, picture, head)
            .child(div().reading().child(prose))
            .children(is_long.then(|| {
                div()
                    .flex()
                    .child(self.rest(Step::Entry(place), is_whole, cx))
            }))
            .children(events)
            .into_any_element()
    }

    /// What the agent wanted to know, and what the user said to that.
    fn answer(
        &mut self,
        place: Place,
        subject: &Subject,
        response: &Response,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette();
        let questions: Vec<_> = match subject {
            Subject::Decisions(decisions) => decisions.iter().map(|it| &it.question[..]).collect(),
            Subject::Tool { .. } => Vec::new(),
            Subject::Elsewhere { words, .. } => words.iter().map(|it| &it[..]).collect(),
        };
        let answers = match response {
            Response::Answers(answers) => &answers[..],
            Response::Approval(_) => &[],
        };
        let pairs = questions.iter().zip(answers).enumerate();
        let pairs = pairs.map(|(nth, (question, answers))| {
            let asked = self.found_text("question", question, 0, place, Part::Question(nth), cx);
            let asked = named("question", question)
                .list()
                .text_color(p.soft)
                .child(asked);
            let answers = answers.iter().enumerate().map(|(mth, answer)| {
                let words = self.found_text("words", answer, 0, place, Part::Answer(nth, mth), cx);
                let has_marks = !self.marks(place, Part::Answer(nth, mth)).is_empty();
                let mentions = self.mentions(answer, cx);
                let desk = self.desk.clone();
                let words = with_links_and_mentions(
                    answer,
                    words,
                    has_marks,
                    mentions,
                    move |session, event, window, cx| {
                        (entries::opens(&desk, session.into()))(event, window, cx);
                    },
                );
                named(("answer", mth), answer).reading().child(words)
            });
            div().id(nth).v_flex().child(asked).children(answers)
        });
        let pairs: Vec<_> = pairs.collect();
        div()
            .id(("answered", place.unsigned_abs()))
            .flex()
            .justify_end()
            .py(pt(8.))
            .child(
                bubble(self.tones(cx), cx)
                    .v_flex()
                    .gap(pt(6.))
                    .children(pairs),
            )
            .into_any_element()
    }
}

/// The bubble with what the user says, in the colours of whoever hears it.
pub fn bubble(hearer: Option<Tones>, cx: &App) -> Div {
    let said = hearer.map_or(cx.palette().said, |tones| tones.said);
    div()
        .max_w(relative(0.75))
        .px(pt(13.))
        .py(pt(7.))
        .rounded(radius::PANE)
        .rounded_br(pt(4.))
        .bg(said)
        .reading()
}

/// How large the portrait of somebody is who speaks.
pub const SPEAKS: Rems = pt(24.);

/// Somebody else who speaks: beside their portrait who they are and what this is, and below that
/// what they say. `name` tells all of the first for whoever hears it.
pub fn speaker<Id: Into<ElementId>>(
    id: Id,
    name: impl Into<SharedString>,
    picture: impl IntoElement,
    head: Div,
) -> Speaker {
    let around = div()
        .id(id)
        .role(Role::Group)
        .aria_label(name)
        .group(SAID)
        .flex()
        .gap(pt(9.))
        .py(pt(6.))
        // At the top, however much is said.
        .child(div().flex_none().child(picture));
    let said = div().relative().v_flex().flex_1().min_w_0().gap(pt(4.));
    let head = head.h_flex().min_h(SPEAKS).gap(pt(8.)).list();
    Speaker {
        around,
        said: said.child(head),
    }
}

/// The name of somebody who speaks, what this is, and when it came.
fn said_by(name: impl Into<Called>, how: &str, at: Timestamp, now: Timestamp, cx: &App) -> Div {
    let p = cx.palette();
    let clock = cx.language().said_at(at, now, &TimeZone::system());
    let about = div().flex_none().second().text_color(p.faint);
    div()
        .child(name.into().drawn(p.soft).font_weight(STRONG))
        .child(about.child(joined([how, &clock])))
}

/// See [`speaker`].
#[derive(IntoElement)]
pub struct Speaker {
    around: Stateful<Div>,
    said: Div,
}

impl ParentElement for Speaker {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.said.extend(elements);
    }
}

impl RenderOnce for Speaker {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.around.test_support().child(self.said)
    }
}

/// In the place of a portrait, for whoever has none.
pub fn pictured(icon: Icon, cx: &App) -> AnyElement {
    let p = cx.palette();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(SPEAKS)
        .rounded(SPEAKS * 0.24)
        .bg(p.quiet)
        .child(icon.regular().text_color(p.soft))
        .into_any_element()
}

/// Text of several parts, which is read out as one.
fn named<Id: Into<ElementId>>(
    id: Id,
    words: &str,
) -> impl IntoElement + ParentElement + Styled + use<Id> {
    let named = div().id(id).role(Role::Label);
    named.aria_label(words.to_owned()).test_support()
}

/// As much of a text as is shown at first.
pub(super) fn beginning(text: &str) -> &str {
    let lines = text.match_indices('\n').nth(LINES - 1).map(|(at, _)| at);
    let characters = text.char_indices().nth(CHARACTERS).map(|(at, _)| at);
    let end = lines.into_iter().chain(characters).min();
    &text[..end.unwrap_or(text.len())]
}

impl Language {
    /// What the sender does with a message.
    pub fn message(self, message: &Message) -> &'static str {
        match message.kind {
            Kind::Job => self.hands_out_a_job(),
            Kind::Question => self.asks(),
            Kind::Reply {
                automatic: false, ..
            } => self.replies(),
            Kind::Reply {
                automatic: true, ..
            } => self.cannot_answer_says_mia(),
            Kind::Handoff => self.hands_this_over(),
            Kind::Report(Verdict::Succeeded) => self.reports_done(),
            Kind::Report(Verdict::Failed) => self.reports_not_done(),
            Kind::Report(Verdict::Missing(_)) => self.has_not_reported_says_mia(),
            Kind::Landing(fate) => match fate {
                Fate::PutOff => self.changes_were_put_off(),
                Fate::SentBack => self.sent_back_to_work(),
                Fate::Proposed => self.changes_were_proposed(),
                Fate::Merged => self.changes_were_merged(),
                Fate::Discarded => self.changes_were_discarded(),
            },
            Kind::SentBack => self.sent_back_to_work(),
            Kind::HandedIn => self.hands_in_its_work(),
            Kind::Judgement { passed: true } => self.finds_the_work_good(),
            Kind::Judgement { passed: false } => self.finds_faults(),
            Kind::Joined => self.work_was_joined(),
            Kind::Undecided => self.sent_back_too_often(),
            Kind::Note => self.mentions_you(),
            Kind::Post(_) => self.names_you_on_the_board(),
        }
    }

    fn detail(self, detail: &Detail) -> String {
        match detail {
            Detail::Draft => self.is_a_draft().into(),
            Detail::Merged => self.was_merged().into(),
            Detail::NotMerged => self.was_not_merged().into(),
            Detail::Approved => self.approved().into(),
            Detail::ChangesRequested => self.changes_requested().into(),
            Detail::ChecksPassed => self.checks_passed().into(),
            Detail::ChecksFailed(checks) => self.checks_failed(&self.list(checks)),
            Detail::Label(label) => label.clone(),
        }
    }

    pub fn event(self, kind: EventKind) -> &'static str {
        match kind {
            EventKind::PullRequestOpened => self.pull_request_opened(),
            EventKind::PullRequestReviewed => self.reviewed(),
            EventKind::PullRequestCommented | EventKind::IssueCommented => self.comment_is_new(),
            EventKind::PullRequestClosed => self.pull_request_closed(),
            EventKind::ChecksFinished => self.checks_finished(),
            EventKind::IssueOpened => self.issue_opened(),
            EventKind::IssueLabeled => self.label_is_new(),
            EventKind::IssueAssigned => self.assigned_to_you(),
        }
    }

    /// What has happened, what came of it, and who did it.
    fn happened(self, event: &GitHubEvent) -> String {
        let kind = self.event(event.kind);
        let detail = event.detail.as_ref().map(|detail| self.detail(detail));
        let parts = [Some(kind), detail.as_deref(), event.by.as_deref()];
        parts
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ·  ")
    }
}

#[cfg(test)]
mod tests {
    use super::beginning;

    #[test]
    fn only_a_long_text_is_cut() {
        assert_eq!(beginning("Fix it\nand test it"), "Fix it\nand test it");
        let lines = "line\n".repeat(30);
        assert_eq!(beginning(&lines).lines().count(), 12);
        let words = "字".repeat(5000);
        assert_eq!(beginning(&words).chars().count(), 1200);
    }
}
