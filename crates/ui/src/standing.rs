//! How a session stands at this moment, with the way on if there has to be one.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{
    Answer, Command, Dialog, Mode, Obstacle, Outcome, ProjectCommand, Retry, Session,
    SessionCommand, SessionState,
};

use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, DecisionCard, Icon, Language, TextSize as _,
    button, note, pt, spoken, window::desk::Desk,
};

/// Nothing, if there is nothing to say beyond what was said.
pub fn standing(
    desk: &Entity<Desk>,
    session: &Session,
    closeup: &Closeup,
    cx: &App,
) -> Option<AnyElement> {
    let l = cx.language();
    let p = cx.palette();
    let now = Timestamp::now();
    if let Some(retry) = &closeup.live().retrying {
        let left = closeup.retries_in(cx.background_executor().now());
        let seconds = left.map(|left| left.as_secs_f32().ceil() as u64);
        let words = l.retry(retry, seconds);
        return Some(note(Icon::Reload, words, cx).into_any_element());
    }
    if let Some(until) = session.state.waits_until(now) {
        let words = l.waits_until(until, now);
        return Some(note(Icon::Waiting, words, cx).into_any_element());
    }
    let quiet = |words: SharedString| {
        let words = spoken(words).list().text_color(p.faint);
        Some(words.py(pt(6.)).into_any_element())
    };
    // With a button for what the user may want to do about it.
    let offer = |words: SharedString, label: &'static str, command: SessionCommand| {
        let line = div().h_flex().flex_wrap().gap(pt(10.)).py(pt(6.));
        let words = spoken(words).list().text_color(p.soft);
        let desk = desk.clone();
        let button = button("offer", label).on_click(move |_, _, cx| {
            desk.update(cx, |desk, cx| desk.send(command.clone(), cx));
        });
        Some(line.child(words).child(button).into_any_element())
    };
    let time = now.duration_since(session.since);
    match &session.state {
        SessionState::Working => quiet(l.lasting(l.pick("Working", "进行中"), time)),
        SessionState::Starting => {
            let words = l.lasting(l.pick("Starting", "正在启动"), time);
            if time.as_mins() < 1 {
                return quiet(words);
            }
            let stop = SessionCommand::Stop(session.id);
            offer(words, l.pick("Stop", "停止"), stop)
        }
        SessionState::Unresponsive => quiet(l.it_may_be_asking().into()),
        SessionState::Unknown => quiet(
            l.pick(
                "The agent runs, but gives no signal of what it does",
                "agent 在运行，但没有报告它在做什么",
            )
            .into(),
        ),
        SessionState::Asking(dialog) if closeup.live().inquiries.is_empty() => {
            let words = match dialog {
                Dialog::Approval => l.pick("Waits for your approval", "等你批准"),
                Dialog::Question => l.pick("Waits for your answer", "等你回答"),
            };
            quiet(words.into())
        }
        SessionState::Idle(Some(Outcome::Failed { .. })) => {
            let question = l.pick("The last turn failed", "上一回合失败了");
            let go_on = l.pick("Go on", "继续");
            let command = SessionCommand::Say {
                session: session.id,
                words: go_on.into(),
                steer: false,
            };
            Some(way_out(desk, question, None, vec![(go_on, command.into())]))
        }
        SessionState::CannotStart(obstacle) => {
            let question = l.pick("The agent cannot start", "agent 启动不了");
            let again = (
                l.pick("Try again", "再试一次"),
                SessionCommand::Resume(session.id).into(),
            );
            let anew = (
                l.pick("Begin a new conversation", "开始新的对话"),
                SessionCommand::BeginAnew(session.id).into(),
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
            Some(way_out(
                desk,
                question,
                Some(l.obstacle(obstacle).into()),
                ways,
            ))
        }
        SessionState::Stopped { interrupted: true } => offer(
            l.pick(
                "The agent was cut off in the middle of its work.",
                "agent 的工作做到一半被中断了。",
            )
            .into(),
            l.pick("Let it go on", "让它继续"),
            SessionCommand::Resume(session.id),
        ),
        // In Chat mode it starts as soon as the user says something.
        SessionState::Stopped { .. } if session.mode == Mode::Terminal => offer(
            l.pick("The agent is not running.", "agent 没有在运行。")
                .into(),
            l.pick("Start it", "启动"),
            SessionCommand::Resume(session.id),
        ),
        SessionState::Asking(_) | SessionState::Idle(_) | SessionState::Stopped { .. } => None,
    }
}

/// Something has gone wrong that the user can do something about, best the first thing.
fn way_out(
    desk: &Entity<Desk>,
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
    let desk = desk.clone();
    let card = DecisionCard::choice("way out", question, answers, move |nth, _, cx| {
        let (_, command) = ways[nth].clone();
        desk.update(cx, |desk, cx| desk.send(command, cx));
    });
    let card = match reason {
        Some(reason) => card.detail(reason),
        None => card,
    };
    div().py(pt(8.)).child(card).into_any_element()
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
        let until = until.to_zoned_datetime(jiff::tz::TimeZone::system());
        let is_today = until.date() == now.to_zoned_datetime(jiff::tz::TimeZone::system()).date();
        let clock = until.strftime(if is_today { "%H:%M" } else { "%-m/%-d %H:%M" });
        match self {
            Self::English => format!("The limit ends at {clock}. The agent can go on in {left}"),
            Self::Chinese => format!("用量限制到 {clock} 结束，{left}后可以继续"),
        }
    }
}
