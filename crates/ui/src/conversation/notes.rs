//! What happens around the conversation: how turns end, and what else is worth a line.

use gpui_kit::{base::SelectableText, component::StyledExt as _, prelude::*, *};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{Crash, Entry, Notice, Nudge, Outcome, PageNews, Passage, Permit, Usage};

use super::{Conversation, copy_button};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, TextSize as _, closeup::Place, height,
    note, pt, radius, spoken,
};

impl Conversation {
    pub(super) fn notice(&self, place: Place, notice: &Notice, cx: &App) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        match notice {
            Notice::Compacted => {
                let rule = || div().flex_1().h(pt(1.)).bg(p.line);
                let words = l.the_agent_made_room();
                div()
                    .h_flex()
                    .py(pt(12.))
                    .gap(pt(10.))
                    .label()
                    .text_color(p.faint)
                    .child(rule())
                    .child(spoken(words))
                    .child(rule())
                    .into_any_element()
            }
            Notice::OnTerminal => {
                let words = l.went_on_in_the_terminal();
                note(Icon::Terminal, words, cx).into_any_element()
            }
            Notice::Remark(words) => note(Icon::Info, words.clone(), cx).into_any_element(),
            Notice::Nudged(nudge) => {
                let words = match nudge {
                    Nudge::GoOn => l.mia_let_it_go_on(),
                    Nudge::ReportMissing => l.mia_asked_for_the_report(),
                    Nudge::ReplyMissing(_) => l.mia_reminded_of_the_question(),
                    Nudge::Pages(news) => {
                        let news = news.iter().map(|news| {
                            note(Icon::Browser, l.page_news(news), cx).into_any_element()
                        });
                        return div().v_flex().children(news).into_any_element();
                    }
                };
                note(Icon::Info, words, cx).into_any_element()
            }
            Notice::Crashed(crash) => div()
                .v_flex()
                .child(note(Icon::Problem, l.crashed(crash), cx))
                .children(last_words(place, crash, cx))
                .into_any_element(),
        }
    }

    /// The end of a turn, with what it took.
    pub(super) fn ended(
        &self,
        place: Place,
        at: Timestamp,
        outcome: &Outcome,
        usage: Option<Usage>,
        cx: &App,
    ) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        let closeup = self.closeup.read(cx);
        let mut began = None;
        let mut said = Vec::new();
        for (_, event) in closeup.events().rev().skip_while(|(it, _)| *it >= place) {
            match &event.entry {
                Entry::User(_) | Entry::Messages(_) | Entry::Woken { .. } => {
                    // What was said in the middle of the turn belongs to it.
                    began = Some(event.at);
                }
                Entry::Ended { .. } | Entry::Notice(Notice::Crashed(_) | Notice::OnTerminal) => {
                    break;
                }
                Entry::Passage(Passage::Text(text)) => said.push(&text[..]),
                _ => {}
            }
        }
        said.reverse();
        let time = began.and_then(|began| l.lasted(at.duration_since(began)));
        let tokens = usage.map(|usage| l.tokens(usage.input + usage.output));
        let parts = [l.outcome(outcome), time, tokens];
        let line = parts.into_iter().flatten().collect::<Vec<_>>();
        let reason = match outcome {
            Outcome::Failed { reason, .. } => Some(reason.clone()),
            _ => None,
        };
        let name = line.join(l.between_clauses());
        div()
            .id(("end", place.unsigned_abs()))
            .v_flex()
            .pt(pt(2.))
            .pb(pt(8.))
            .child(
                div()
                    .h_flex()
                    .gap(pt(6.))
                    .min_h(height::SMALL)
                    .label()
                    .text_color(p.faint)
                    .when(!line.is_empty(), |row| {
                        row.child(
                            div()
                                .id("took")
                                .role(Role::Label)
                                .aria_label(name)
                                .test_support()
                                .child(line.join("  ·  ")),
                        )
                    })
                    .children((!said.is_empty()).then(|| {
                        let answer = l.copy_the_answer();
                        copy_button("copy", said.join("\n\n"), cx)
                            .tooltip(answer)
                            .accessibility_label(answer)
                    })),
            )
            .children(reason.map(|reason| {
                div()
                    .id("reason")
                    .role(Role::Label)
                    .aria_label(reason.clone())
                    .test_support()
                    .list()
                    .text_color(p.soft)
                    .child(SelectableText::new("words", reason).in_paint_order())
            }))
            .into_any_element()
    }
}

/// What a program said before it ended.
pub(super) fn last_words(
    place: Place,
    crash: &Crash,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let words = SharedString::from(crash.words.trim().to_owned());
    let p = cx.palette();
    (!words.is_empty()).then(|| {
        div()
            .id(("last words", place.unsigned_abs()))
            .role(Role::Group)
            .aria_label(words.clone())
            .test_support()
            .ml(pt(18.))
            .mb(pt(6.))
            .px(pt(10.))
            .py(pt(6.))
            .rounded(radius::CONTROL)
            .bg(p.well)
            .code()
            .child(SelectableText::new("words", words).in_paint_order())
    })
}

impl Language {
    /// What has come of what the agent needed the user for in the browser.
    fn page_news(self, news: &PageNews) -> String {
        match news {
            PageNews::Allowed(Permit::Host { host }) => self.page_of_host_allowed(host),
            PageNews::Refused(Permit::Host { host }) => self.page_of_host_refused(host),
            PageNews::Allowed(Permit::Upload { files, to }) => {
                self.upload_allowed(&self.files(files), to)
            }
            PageNews::Refused(Permit::Upload { files, to }) => {
                self.upload_refused(&self.files(files), to)
            }
            PageNews::Back(_) => self.page_given_back().into(),
            PageNews::Gone(_) => self.page_closed_meanwhile().into(),
        }
    }

    pub(super) fn crashed(self, crash: &Crash) -> String {
        match crash.code {
            Some(code) => self.program_ended_with(&code.to_string()),
            None => self.program_was_killed().into(),
        }
    }

    fn outcome(self, outcome: &Outcome) -> Option<String> {
        let word = match outcome {
            Outcome::Completed => return None,
            Outcome::Interrupted => self.interrupted(),
            Outcome::Failed { .. } => self.step_failed(),
        };
        Some(word.into())
    }

    /// How long something took, to the second as long as that says something. A moment is not
    /// worth a word.
    pub fn lasted(self, time: SignedDuration) -> Option<String> {
        let seconds = time.as_secs().max(0);
        Some(match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
            (0, 0, 0) => return None,
            (0, 0, _) => self.seconds(seconds),
            (0, minutes, 0) => self.minutes(minutes),
            (0, minutes, seconds) => {
                self.larger_and_smaller(&self.minutes(minutes), &self.seconds(seconds))
            }
            (hours, minutes, _) => {
                self.larger_and_smaller(&self.hours(hours), &self.minutes(minutes))
            }
        })
    }

    pub fn tokens(self, count: u64) -> String {
        self.count_of_tokens(&rounded(count))
    }
}

/// A count as exactly as it matters.
pub fn rounded(count: u64) -> String {
    match count {
        ..1_000 => count.to_string(),
        1_000..10_000 => format!("{:.1}k", count as f64 / 1_000.),
        10_000..1_000_000 => format!("{}k", count / 1_000),
        _ => format!("{:.1}M", count as f64 / 1_000_000.),
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use crate::Language;

    #[test]
    fn a_time_is_told_as_exactly_as_it_matters() {
        for (seconds, english, chinese) in [
            (1, "1 s", "1 秒"),
            (59, "59 s", "59 秒"),
            (192, "3 min 12 s", "3 分 12 秒"),
            (300, "5 min", "5 分"),
            (3600 + 5 * 60 + 9, "1 h 5 min", "1 小时 5 分"),
        ] {
            let time = SignedDuration::from_secs(seconds);
            assert_eq!(Language::English.lasted(time).unwrap(), english);
            assert_eq!(Language::Chinese.lasted(time).unwrap(), chinese);
        }
        assert_eq!(
            Language::English.lasted(SignedDuration::from_millis(999)),
            None
        );
    }

    #[test]
    fn tokens_are_rounded() {
        for (count, expected) in [
            (0, "0 tokens"),
            (999, "999 tokens"),
            (1_240, "1.2k tokens"),
            (48_900, "48k tokens"),
            (1_260_000, "1.3M tokens"),
        ] {
            assert_eq!(Language::English.tokens(count), expected);
        }
    }
}
