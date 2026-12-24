//! What the user, other bots and automations say, and how the user has answered.

use gpui_kit::{
    assets::IconName,
    component::{Icon, StyledExt as _},
    prelude::*,
    *,
};
use mia_domain::{
    Detail, Entry, EventKind, Eyes, Fate, GitHubEvent, Kind, Message, MessageId, Passage, Response,
    Subject, Verdict,
};

use super::{
    Conversation, TextOf,
    find::Part,
    prose::{Flow, prose},
    rows::Step,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, BotFace, Language, TextSize as _, button,
    closeup::Place, spoken,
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
            Entry::User(text) => self.users_words(place, &text, cx),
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
            } => self.woken(place, automation, &instructions, &events, cx),
            Entry::Passage(Passage::Text(text)) => self.passage(TextOf::Entry(place), &text, cx),
            Entry::Answered { inquiry, response } => {
                self.answer(place, &inquiry.subject, &response, cx)
            }
            Entry::Notice(notice) => self.notice(place, &notice, cx),
            Entry::Ended { outcome, usage } => self.ended(place, event.at, &outcome, usage, cx),
            // These are steps.
            Entry::Passage(Passage::Reasoning(_)) | Entry::Tool { .. } => div().into_any_element(),
        }
    }

    /// At the right and on a ground of its own, letter by letter as it was typed.
    fn users_words(&mut self, place: Place, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let beginning = beginning(text);
        let is_long = beginning.len() < text.len();
        let is_whole = !is_long || self.unabridged.contains(&Step::Entry(place));
        let shown = if is_whole { text } else { beginning };
        div()
            .id("user")
            .role(Role::Group)
            .aria_label(l.you_said(text))
            .test_support()
            .v_flex()
            .items_end()
            .pt(px(22.))
            .pb(px(10.))
            .child(
                div()
                    .max_w(relative(0.86))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .bg(p.canvas)
                    .reading()
                    .child(self.found_text("words", shown, 0, place, Part::Words, cx)),
            )
            .children(is_long.then(|| self.rest(Step::Entry(place), is_whole, cx)))
            .into_any_element()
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
            false => l.pick("Show all", "显示全部"),
            true => l.pick("Show less", "收起"),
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

    /// Under the face and name of whoever sent it.
    fn message(&mut self, place: Place, id: MessageId, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(message) = workbench.message(id) else {
            let gone = l.pick(
                "A message that mia no longer has",
                "一条 mia 已经没有的消息",
            );
            let gone = spoken(gone).list().text_color(p.faint).py(px(8.));
            return gone.into_any_element();
        };
        let sender = workbench.bot_of(message.from);
        let sender = sender.and_then(|bot| workbench.bot(bot));
        let name = l.party(message.from, &workbench);
        let face = sender.map(|bot| BotFace::new("sender", bot.face, Eyes::Idle, px(22.)));
        let how = l.message(message);
        let state = self.text(TextOf::Message(place, id), &message.text, cx);
        framed(("message", id.0), face, name, how, cx)
            .child(div().reading().child(prose(&state, Flow::Still, cx)))
            .into_any_element()
    }

    /// What an automation has woken the bot for, and what has happened on GitHub.
    fn woken(
        &mut self,
        place: Place,
        automation: String,
        instructions: &str,
        events: &[GitHubEvent],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let picture = Icon::new(IconName::CalendarClock).size(px(16.));
        let picture = picture.flex_none().text_color(p.faint);
        let how = l.pick("wakes the bot", "唤醒了 bot");
        let state = self.text(TextOf::Entry(place), instructions, cx);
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
                        .text_color(p.faint)
                        .child(format!("#{}  ·  {what}", event.number)),
                )
        });
        let events: Vec<_> = events.collect();
        let id = ("woken", place.unsigned_abs());
        framed(id, Some(picture), automation.into(), how, cx)
            .child(div().reading().child(prose(&state, Flow::Still, cx)))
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
                named(("answer", mth), answer)
                    .reading()
                    .child(self.found_text("words", answer, 0, place, Part::Answer(nth, mth), cx))
            });
            div().id(nth).v_flex().child(asked).children(answers)
        });
        let pairs: Vec<_> = pairs.collect();
        div()
            .id(("answered", place.unsigned_abs()))
            .flex()
            .justify_end()
            .py(px(10.))
            .child(
                div()
                    .v_flex()
                    .gap(px(8.))
                    .max_w(relative(0.86))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(12.))
                    .bg(p.canvas)
                    .children(pairs),
            )
            .into_any_element()
    }
}

/// Around what does not come from the user.
pub fn frame<Id: Into<ElementId>>(
    id: Id,
    name: String,
    cx: &App,
) -> impl IntoElement + ParentElement + use<Id> {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(name)
        .test_support()
        .v_flex()
        .my(px(10.))
        .px(px(14.))
        .pt(px(10.))
        .pb(px(12.))
        .gap(px(6.))
        .rounded(px(10.))
        .border_1()
        .border_color(cx.palette().line)
}

/// A frame that begins with who says it and how.
fn framed<Id: Into<ElementId>, Picture: IntoElement>(
    id: Id,
    picture: Option<Picture>,
    name: SharedString,
    how: &'static str,
    cx: &App,
) -> impl IntoElement + ParentElement + use<Id, Picture> {
    frame(id, format!("{name} {how}"), cx).child(
        div()
            .h_flex()
            .gap(px(8.))
            .list()
            .children(picture)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .child(div().flex_none().text_color(cx.palette().faint).child(how)),
    )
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
    fn you_said(self, text: &str) -> String {
        match self {
            Self::English => format!("You: {text}"),
            Self::Chinese => format!("你：{text}"),
        }
    }

    /// What the sender does with a message.
    pub fn message(self, message: &Message) -> &'static str {
        match message.kind {
            Kind::Job => self.pick("hands out a job", "交代任务"),
            Kind::Question => self.pick("asks", "问"),
            Kind::Reply {
                automatic: false, ..
            } => self.pick("replies", "回复"),
            Kind::Reply {
                automatic: true, ..
            } => self.pick("cannot answer, says mia", "没法回答（mia 代为说明）"),
            Kind::Handoff => self.pick("hands this over", "转交"),
            Kind::Report(Verdict::Succeeded) => self.pick("reports: done", "报告：完成了"),
            Kind::Report(Verdict::Failed) => self.pick("reports: not done", "报告：没有完成"),
            Kind::Report(Verdict::Missing(_)) => {
                self.pick("has not reported, says mia", "没有交报告（mia 代为说明）")
            }
            Kind::Landing(fate) => match fate {
                Fate::PutOff => self.pick("changes put off", "改动先放着"),
                Fate::SentBack => self.pick("sent back to work", "被退回继续改"),
                Fate::Proposed => {
                    self.pick("changes are in a pull request", "改动已提 PR")
                }
                Fate::Merged => self.pick("changes merged", "改动已合并"),
                Fate::Discarded => self.pick("changes discarded", "改动已丢弃"),
            },
            Kind::Note => self.pick("mentions", "告知"),
        }
    }

    fn detail(self, detail: &Detail) -> String {
        match self {
            Self::English => detail.words(),
            Self::Chinese => match detail {
                Detail::Draft => "草稿".into(),
                Detail::Merged => "已合并".into(),
                Detail::NotMerged => "没有合并".into(),
                Detail::Approved => "批准".into(),
                Detail::ChangesRequested => "要求修改".into(),
                Detail::ChecksPassed => "通过了".into(),
                Detail::ChecksFailed(checks) => format!("没有通过：{}", checks.join("、")),
                Detail::Label(label) => label.clone(),
            },
        }
    }

    pub fn event(self, kind: EventKind) -> &'static str {
        match kind {
            EventKind::PullRequestOpened => self.pick("pull request opened", "新的 pull request"),
            EventKind::PullRequestReviewed => self.pick("reviewed", "有了审查意见"),
            EventKind::PullRequestCommented | EventKind::IssueCommented => {
                self.pick("new comment", "新评论")
            }
            EventKind::PullRequestClosed => self.pick("pull request closed", "pull request 已关闭"),
            EventKind::ChecksFinished => self.pick("checks finished", "检查跑完了"),
            EventKind::IssueOpened => self.pick("issue opened", "新的 issue"),
            EventKind::IssueLabeled => self.pick("new label", "加了标签"),
            EventKind::IssueAssigned => self.pick("assigned to you", "分配给了你"),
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
