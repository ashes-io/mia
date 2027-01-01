//! What happens around the conversation: how turns end, and what else is worth a line.

use gpui_kit::{base::SelectableText, component::StyledExt as _, prelude::*, *};
use jiff::SignedDuration;
use mia_domain::{Crash, Notice, Nudge, Outcome, PageNews, Permit};

use super::Conversation;
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Sign, Surfaces as _, TextSize as _,
    closeup::Place, note, pt, sign, spoken,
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
            Notice::NoSuchCommand(name) => {
                note(Icon::Info, l.no_such_command(name), cx).into_any_element()
            }
            Notice::NoGoal => note(Icon::Info, l.no_goal(), cx).into_any_element(),
            Notice::Nudged(nudge) => {
                let words = match nudge {
                    Nudge::GoOn => l.mia_let_it_go_on(),
                    Nudge::ReportMissing => l.mia_asked_for_the_report(),
                    Nudge::ReplyMissing(_) => l.mia_reminded_of_the_question(),
                    Nudge::Silence => l.mia_said_how_the_mission_stands(),
                    Nudge::ContextFull => l.mia_said_that_the_context_is_full(),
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

    /// The end of a turn, if it did not end as it should.
    pub(super) fn ended(&self, place: Place, outcome: &Outcome, cx: &App) -> AnyElement {
        let l = cx.language();
        let (state, words, reason) = match outcome {
            Outcome::Completed => return div().into_any_element(),
            Outcome::Interrupted => (Sign::Stopped, l.interrupted(), None),
            Outcome::Failed { reason, .. } => {
                let reason = Some(reason.clone()).filter(|it| !it.trim().is_empty());
                (Sign::Failed, l.step_failed(), reason)
            }
        };
        let p = cx.palette();
        div()
            .id(("end", place.unsigned_abs()))
            .flex()
            .gap(pt(8.))
            .py(pt(5.))
            .detail()
            .text_color(p.soft)
            .child(div().flex_none().pt(pt(1.)).child(sign(state, pt(14.), cx)))
            .child(spoken(words).flex_none())
            .children(reason.map(|reason| {
                div()
                    .id("reason")
                    .role(Role::Label)
                    .aria_label(reason.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .text_color(p.faint)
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
            .well(cx)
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
    let (unit, sign) = match count {
        ..1_000 => return count.to_string(),
        1_000..1_000_000 => (1_000, "k"),
        _ => (1_000_000, "M"),
    };
    if count >= 10 * unit {
        return format!("{}{sign}", count / unit);
    }
    let few = format!("{:.1}", count as f64 / unit as f64);
    format!("{}{sign}", few.trim_end_matches(".0"))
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
            assert_eq!(Language::EN.lasted(time).unwrap(), english);
            assert_eq!(Language::ZH_HANS.lasted(time).unwrap(), chinese);
        }
        assert_eq!(Language::EN.lasted(SignedDuration::from_millis(999)), None);
    }

    #[test]
    fn tokens_are_rounded() {
        for (count, expected) in [
            (0, "0 tokens"),
            (999, "999 tokens"),
            (1_000, "1k tokens"),
            (1_240, "1.2k tokens"),
            (48_900, "48k tokens"),
            (1_260_000, "1.3M tokens"),
            (2_000_000, "2M tokens"),
            (100_000_000, "100M tokens"),
        ] {
            assert_eq!(Language::EN.tokens(count), expected);
        }
    }
}
