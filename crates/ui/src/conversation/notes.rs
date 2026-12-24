//! What happens around the conversation: how turns end, and what else is worth a line.

use gpui_kit::{assets::IconName, base::SelectableText, component::StyledExt as _, prelude::*, *};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{Crash, Entry, Notice, Nudge, Outcome, PageNews, Passage, Permit, Usage};

use super::{Conversation, copy_button};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Language, TextSize as _, closeup::Place, note, spoken,
};

impl Conversation {
    pub(super) fn notice(&self, place: Place, notice: &Notice, cx: &App) -> AnyElement {
        let l = cx.language();
        let p = cx.palette();
        match notice {
            Notice::Compacted => {
                let rule = || div().flex_1().h(px(1.)).bg(p.line);
                let words = l.pick(
                    "The agent summed up what came before, to make room",
                    "为了腾出空间，agent 把之前的内容概括了",
                );
                div()
                    .h_flex()
                    .py(px(16.))
                    .gap(px(12.))
                    .label()
                    .text_color(p.faint)
                    .child(rule())
                    .child(spoken(words))
                    .child(rule())
                    .into_any_element()
            }
            Notice::OnTerminal => {
                let words = l.pick(
                    "The conversation went on in the agent's own interface. The agent remembers \
                     what was said there, but it is not shown here.",
                    "对话在 agent 自己的界面里继续过。那里说的话 agent 都记得，但这里看不到。",
                );
                note(IconName::SquareTerminal, words, cx).into_any_element()
            }
            Notice::Remark(words) => note(IconName::Info, words.clone(), cx).into_any_element(),
            Notice::Nudged(nudge) => {
                let words = match nudge {
                    Nudge::GoOn => l.pick(
                        "mia told the agent to go on where it was cut off",
                        "mia 让 agent 从中断的地方继续",
                    ),
                    Nudge::ReportMissing => l.pick(
                        "mia asked the agent for the report that is still missing",
                        "mia 提醒 agent 还没有交报告",
                    ),
                    Nudge::ReplyMissing(_) => l.pick(
                        "mia reminded the agent of a question that still waits for its answer",
                        "mia 提醒 agent 还有一个问题没有回答",
                    ),
                    Nudge::Pages(news) => {
                        let news = news.iter().map(|news| {
                            note(IconName::Globe, l.page_news(news), cx).into_any_element()
                        });
                        return div().v_flex().children(news).into_any_element();
                    }
                };
                note(IconName::Info, words, cx).into_any_element()
            }
            Notice::Crashed(crash) => div()
                .v_flex()
                .child(note(IconName::CircleAlert, l.crashed(crash), cx))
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
        let name = line.join(l.pick(", ", "，"));
        div()
            .id(("end", place.unsigned_abs()))
            .v_flex()
            .pt(px(2.))
            .pb(px(10.))
            .child(
                div()
                    .h_flex()
                    .gap(px(6.))
                    .min_h(px(28.))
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
                        let answer = l.pick("Copy the answer", "复制回答");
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
            .ml(px(22.))
            .mb(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(p.canvas.alpha(0.6))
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
        match (self, crash.code) {
            (Self::English, Some(code)) => {
                format!("The agent's program ended unexpectedly, with code {code}")
            }
            (Self::English, None) => "The agent's program was killed".into(),
            (Self::Chinese, Some(code)) => format!("agent 的程序意外退出，代码 {code}"),
            (Self::Chinese, None) => "agent 的程序被杀掉了".into(),
        }
    }

    fn outcome(self, outcome: &Outcome) -> Option<String> {
        let word = match outcome {
            Outcome::Completed => return None,
            Outcome::Interrupted => self.pick("Interrupted", "已中断"),
            Outcome::Failed { .. } => self.pick("Failed", "失败"),
        };
        Some(word.into())
    }

    /// How long something took, to the second as long as that says something. A moment is not
    /// worth a word.
    pub(super) fn lasted(self, time: SignedDuration) -> Option<String> {
        let seconds = time.as_secs().max(0);
        let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
        let [h, min, s] = match self {
            Self::English => [" h", " min", " s"],
            Self::Chinese => [" 小时", " 分", " 秒"],
        };
        let lasted = match (hours, minutes) {
            (0, 0) if seconds == 0 => return None,
            (0, 0) => format!("{seconds}{s}"),
            (0, _) if seconds % 60 == 0 => format!("{minutes}{min}"),
            (0, _) => format!("{minutes}{min} {}{s}", seconds % 60),
            _ => format!("{hours}{h} {minutes}{min}"),
        };
        Some(lasted)
    }

    pub fn tokens(self, count: u64) -> String {
        let count = match count {
            ..1_000 => count.to_string(),
            1_000..10_000 => format!("{:.1}k", count as f64 / 1_000.),
            10_000..1_000_000 => format!("{}k", count / 1_000),
            _ => format!("{:.1}M", count as f64 / 1_000_000.),
        };
        match self {
            Self::English => format!("{count} tokens"),
            Self::Chinese => format!("{count} token"),
        }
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
