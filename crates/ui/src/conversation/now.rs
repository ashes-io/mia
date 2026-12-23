//! How a session stands at this moment, below everything that was said.

use gpui_kit::{assets::IconName, component::StyledExt as _, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{
    Answer, Command, Dialog, InquiryId, Obstacle, Outcome, ProjectCommand, Retry, SessionCommand,
    SessionState,
};

use super::{Conversation, notes::note};
use crate::{
    ActiveLanguage as _, ActivePalette as _, DecisionCard, Language, TextSize as _, asking, button,
    spoken, window::desk::Shown,
};

impl Conversation {
    /// What the agent asks, where its work has stopped.
    pub(super) fn inquiry(
        &self,
        id: &InquiryId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(inquiry) = self.closeup.read(cx).inquiry(id).cloned() else {
            return div().into_any_element();
        };
        let since = self.state(cx).map(|session| session.since);
        let card = asking::card(
            &self.desk,
            self.session,
            &inquiry,
            Shown::InPlace,
            window,
            cx,
        );
        let card = match since {
            Some(since) => card.since(since),
            None => card,
        };
        div().py(px(10.)).child(card).into_any_element()
    }

    pub(super) fn now(&self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = cx.language();
        let Some(session) = self.state(cx).cloned() else {
            return div().into_any_element();
        };
        let now = Timestamp::now();
        let retrying = self.closeup.read(cx).live().retrying.clone();
        if let Some(retry) = retrying {
            let left = (self.closeup.read(cx)).retries_in(cx.background_executor().now());
            let seconds = left.map(|left| left.as_secs_f32().ceil() as u64);
            let words = l.retry(&retry, seconds);
            return note(IconName::RefreshCw, words, cx).into_any_element();
        }
        if let Some(until) = session.state.waits_until(now) {
            let words = l.waits_until(until, now);
            return note(IconName::Clock, words, cx).into_any_element();
        }
        let standing = |words: SharedString| {
            let words = spoken(words).list().text_color(cx.palette().faint);
            words.py(px(6.)).into_any_element()
        };
        let time = now.duration_since(session.since);
        match &session.state {
            SessionState::Working => standing(l.lasting(l.pick("Working", "进行中"), time)),
            SessionState::Starting => {
                let words = l.lasting(l.pick("Starting", "正在启动"), time);
                if time.as_mins() < 1 {
                    return standing(words);
                }
                let stop = SessionCommand::Stop(self.session);
                self.offer(words, l.pick("Stop", "停止"), stop, cx)
            }
            SessionState::Unknown => standing(
                l.pick(
                    "The agent runs, but gives no signal of what it does",
                    "agent 在运行，但没有报告它在做什么",
                )
                .into(),
            ),
            SessionState::Asking(dialog) if self.closeup.read(cx).live().inquiries.is_empty() => {
                let words = match dialog {
                    Dialog::Approval => l.pick("Waits for your approval", "等你批准"),
                    Dialog::Question => l.pick("Waits for your answer", "等你回答"),
                };
                standing(words.into())
            }
            SessionState::Idle(Some(Outcome::Failed { .. })) => {
                let question = l.pick("The last turn failed", "上一回合失败了");
                let go_on = l.pick("Go on", "继续");
                let command = SessionCommand::Say {
                    session: self.session,
                    text: go_on.into(),
                    steer: false,
                };
                self.way_out(question, None, vec![(go_on, command.into())])
            }
            SessionState::CannotStart(obstacle) => {
                let question = l.pick("The agent cannot start", "agent 启动不了");
                let again = (
                    l.pick("Try again", "再试一次"),
                    SessionCommand::Resume(self.session).into(),
                );
                let anew = (
                    l.pick("Begin a new conversation", "开始新的对话"),
                    SessionCommand::BeginAnew(self.session).into(),
                );
                let ways = match (obstacle, session.project) {
                    (Obstacle::NotTrusted, Some(project)) => {
                        let trust = ProjectCommand::Trust {
                            project,
                            trusted: true,
                        };
                        vec![(l.pick("Trust the project", "信任这个项目"), trust.into())]
                    }
                    (Obstacle::ConversationLost, _) => vec![anew],
                    // It may be the old conversation that the agent cannot bear.
                    (Obstacle::Crashed(_), _) if session.native_id.is_some() => vec![again, anew],
                    _ => vec![again],
                };
                self.way_out(question, Some(l.obstacle(obstacle)), ways)
            }
            SessionState::Stopped { interrupted: true } => {
                let words = l.pick(
                    "The agent was cut off in the middle of its work.",
                    "agent 的工作做到一半被中断了。",
                );
                let resume = SessionCommand::Resume(self.session);
                self.offer(words, l.pick("Let it go on", "让它继续"), resume, cx)
            }
            SessionState::Asking(_) | SessionState::Idle(_) | SessionState::Stopped { .. } => {
                div().into_any_element()
            }
        }
    }

    /// How things stand, and a button for what the user may want to do about it.
    fn offer(
        &self,
        words: impl Into<SharedString>,
        label: &'static str,
        command: SessionCommand,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let send = cx.listener(move |this, _: &ClickEvent, _, cx| {
            let command = command.clone();
            this.desk.update(cx, |desk, cx| desk.send(command, cx));
        });
        div()
            .h_flex()
            .flex_wrap()
            .gap(px(12.))
            .py(px(8.))
            .child(spoken(words).list().text_color(cx.palette().soft))
            .child(button("offer", label).on_click(send))
            .into_any_element()
    }

    /// Something has gone wrong that the user can do something about, best the first thing.
    fn way_out(
        &self,
        question: &'static str,
        reason: Option<SharedString>,
        ways: Vec<(&'static str, Command)>,
    ) -> AnyElement {
        let answer = |(nth, (label, _)): (usize, &(&str, Command))| Answer {
            text: (*label).into(),
            recommended: nth == 0,
            ..Answer::default()
        };
        let answers = ways.iter().enumerate().map(answer).collect();
        let desk = self.desk.clone();
        let card = DecisionCard::choice("way out", question, answers, move |nth, _, cx| {
            let (_, command) = ways[nth].clone();
            desk.update(cx, |desk, cx| desk.send(command, cx));
        });
        let card = match reason {
            Some(reason) => card.detail(reason),
            None => card,
        };
        div().py(px(10.)).child(card).into_any_element()
    }
}

impl Language {
    /// A state, and how long it has lasted if that is more than a moment.
    fn lasting(self, state: &str, time: jiff::SignedDuration) -> SharedString {
        match time.as_mins() {
            ..1 => state.to_owned().into(),
            _ => format!("{state}  ·  {}", self.elapsed(time)).into(),
        }
    }

    fn retry(self, retry: &Retry, seconds: Option<u64>) -> String {
        let Retry {
            reason,
            attempt,
            last,
            ..
        } = retry;
        match self {
            Self::English => {
                let last = last.map_or(String::new(), |last| format!(" of {last}"));
                let wait = seconds.map_or(String::new(), |seconds| format!(" in {seconds} s"));
                format!("The model could not be reached: {reason}. Attempt {attempt}{last}{wait}")
            }
            Self::Chinese => {
                let last = last.map_or(String::new(), |last| format!("，最多 {last} 次"));
                let wait = seconds.map_or(String::new(), |seconds| format!("{seconds} 秒后"));
                format!("连不上模型：{reason}。{wait}第 {attempt} 次尝试{last}")
            }
        }
    }

    fn waits_until(self, until: Timestamp, now: Timestamp) -> String {
        let left = self.left(until.duration_since(now));
        let until = until.to_zoned(jiff::tz::TimeZone::system());
        let is_today = until.date() == now.to_zoned(jiff::tz::TimeZone::system()).date();
        let clock = until.strftime(if is_today { "%H:%M" } else { "%-m/%-d %H:%M" });
        match self {
            Self::English => format!("The limit ends at {clock}. The agent can go on in {left}"),
            Self::Chinese => format!("用量限制到 {clock} 结束，{left}后可以继续"),
        }
    }
}
