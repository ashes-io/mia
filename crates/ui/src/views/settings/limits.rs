//! What keeps bots from talking forever and from doing too much at once.

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::SignedDuration;
use mia_domain::Limits;
use serde::Deserialize as _;

use super::{
    head,
    words::{Problem, whole},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TextSize as _, form,
    form_name, text_field, window::desk::Desk,
};

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let limits = in_force(desk, cx);
    cx.new(|cx| {
        let fields = Bound::ALL.map(|bound| {
            let desk = desk.clone();
            let usual = bound.get(&Limits::default());
            let use_text = move |text: &str, cx: &mut App| {
                let number = match text {
                    "" => usual,
                    text => bound.read(text)?,
                };
                let old = in_force(&desk, cx);
                let mut limits = old.clone();
                bound.set(&mut limits, number);
                if limits != old {
                    let value = serde_json::to_value(limits).expect("it consists of plain values");
                    desk.update(cx, |desk, cx| desk.set(Limits::NAME, value, cx));
                }
                Ok(())
            };
            let (now, usual) = (bound.get(&limits).to_string(), usual.to_string());
            let field = LiveText::new(now, usual, use_text, window, cx);
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        });
        Page { fields }
    })
    .into()
}

/// The limits as the user has left them.
fn in_force(desk: &Entity<Desk>, cx: &App) -> Limits {
    let kept = desk.read(cx).setting(Limits::NAME);
    // What cannot be read has no effect in the engine either.
    kept.and_then(|kept| Limits::deserialize(kept).ok())
        .unwrap_or_default()
}

struct Page {
    fields: [Entity<LiveText<Problem>>; Bound::ALL.len()],
}

/// A number the user can set.
#[derive(Clone, Copy, PartialEq)]
pub enum Bound {
    Sessions,
    Turns,
    Hops,
    PerPair,
    PairMinutes,
    RepeatSeconds,
    RunsADay,
}

impl Bound {
    pub const ALL: [Self; 7] = [
        Self::Sessions,
        Self::Turns,
        Self::Hops,
        Self::PerPair,
        Self::PairMinutes,
        Self::RepeatSeconds,
        Self::RunsADay,
    ];

    fn get(self, limits: &Limits) -> u32 {
        let number = match self {
            Self::Sessions => limits.sessions as i64,
            Self::Turns => limits.turns.into(),
            Self::Hops => limits.hops.into(),
            Self::PerPair => limits.per_pair as i64,
            Self::PairMinutes => limits.pair_window.as_mins(),
            Self::RepeatSeconds => limits.repeat_window.as_secs(),
            Self::RunsADay => limits.runs_a_day.into(),
        };
        number.try_into().unwrap_or(u32::MAX)
    }

    fn set(self, limits: &mut Limits, number: u32) {
        match self {
            Self::Sessions => limits.sessions = number as usize,
            Self::Turns => limits.turns = number,
            Self::Hops => limits.hops = number,
            Self::PerPair => limits.per_pair = number as usize,
            Self::PairMinutes => limits.pair_window = SignedDuration::from_mins(number.into()),
            Self::RepeatSeconds => limits.repeat_window = SignedDuration::from_secs(number.into()),
            Self::RunsADay => limits.runs_a_day = number,
        }
    }

    fn read(self, text: &str) -> Result<u32, Problem> {
        let (min, max) = match self {
            Self::Sessions => (1, 64),
            Self::Turns | Self::Hops => (1, 10_000),
            Self::PerPair | Self::RunsADay => (1, 1000),
            Self::PairMinutes => (1, 24 * 60),
            Self::RepeatSeconds => (0, 60 * 60),
        };
        whole(text, min, max)
    }
}

impl Page {
    fn number(&self, bound: Bound, name: &'static str, cx: &App) -> Div {
        let text = self.fields[bound as usize].read(cx);
        div().w(px(72.)).child(text_field(text.input(), name, cx))
    }

    fn problem(&self, bound: Bound, l: Language, cx: &App) -> Option<SharedString> {
        let text = self.fields[bound as usize].read(cx);
        text.problem().map(|problem| l.complaint(problem))
    }

    /// A line with one number, and what it counts.
    fn line(&self, bound: Bound, l: Language, cx: &App) -> FormLine {
        let (name, unit, hint) = l.bound(bound);
        let field = div()
            .h_flex()
            .gap(px(8.))
            .child(self.number(bound, name, cx))
            .child(words(unit, cx));
        FormLine::new(name, field)
            .hint(hint)
            .problem(self.problem(bound, l, cx))
    }

    /// How many messages within how much time.
    fn pair(&self, l: Language, cx: &App) -> FormLine {
        let (name, unit, hint) = l.bound(Bound::PerPair);
        let (minutes, minute, _) = l.bound(Bound::PairMinutes);
        let fields = div()
            .h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(self.number(Bound::PerPair, name, cx))
            .child(words(unit, cx))
            .child(self.number(Bound::PairMinutes, minutes, cx))
            .child(words(minute, cx));
        let problem = self.problem(Bound::PerPair, l, cx);
        FormLine::new(name, fields)
            .hint(hint)
            .problem(problem.or_else(|| self.problem(Bound::PairMinutes, l, cx)))
    }
}

fn words(words: &'static str, cx: &App) -> Div {
    div().list().text_color(cx.palette().soft).child(words)
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let by_themselves = [
            self.line(Bound::Sessions, l, cx),
            self.line(Bound::RunsADay, l, cx),
        ];
        let among_bots = [
            self.line(Bound::Turns, l, cx),
            self.line(Bound::Hops, l, cx),
            self.pair(l, cx),
            self.line(Bound::RepeatSeconds, l, cx),
        ];
        div()
            .v_flex()
            .gap(px(14.))
            .child(head(
                l.pick("Limits", "上限"),
                l.pick(
                    "They keep bots from talking in circles and from doing too much at once. An \
                     empty field stands for the usual value.",
                    "防止 bot 之间说个没完，或同时做太多事。留空就用平常的值。",
                ),
                cx,
            ))
            .child(form(by_themselves, cx))
            .child(form_name(
                l.pick("Among bots", "bot 之间"),
                Some(l.pick(
                    "At one of these limits, the bots pause until you say something.",
                    "到了其中一个上限，bot 就停下来，等你说话。",
                )),
                cx,
            ))
            .child(form(among_bots, cx))
    }
}

impl Language {
    /// What a bound is called, what stands after its number, and what it is for.
    pub(super) fn bound(self, bound: Bound) -> (&'static str, &'static str, &'static str) {
        match bound {
            Bound::Sessions => (
                self.pick("Sessions at once", "同时工作的会话"),
                self.pick("sessions", "个会话"),
                self.pick(
                    "An agent you speak to yourself always answers.",
                    "你亲自对话的 agent 不受此限。",
                ),
            ),
            Bound::RunsADay => (
                self.pick("Runs of an automation", "一个自动化的运行"),
                self.pick("in a day", "次，每天"),
                self.pick(
                    "Only when GitHub or the bot itself sets it off. Times that you set always hold.",
                    "只限由 GitHub 或 bot 自己引起的。你定的时间不受此限。",
                ),
            ),
            Bound::Turns => (
                self.pick("Turns without you", "没有你参与的回合"),
                self.pick("turns", "个回合"),
                self.pick(
                    "How much agents may do in all after one word of yours.",
                    "你说一句话之后，各个 agent 加起来最多能做多少。",
                ),
            ),
            Bound::Hops => (
                self.pick("Messages in a row", "接连的消息"),
                self.pick("messages", "条消息"),
                self.pick(
                    "Each one sent because of the one before.",
                    "每一条都由前一条引起。",
                ),
            ),
            Bound::PerPair => (
                self.pick("Between the same two", "同样两方之间"),
                self.pick("messages within", "条消息，在"),
                self.pick(
                    "From one bot to another, or between a bot and a worker.",
                    "从一个 bot 到另一个，或 bot 与 worker 之间。",
                ),
            ),
            Bound::PairMinutes => (
                self.pick("Minutes", "分钟"),
                self.pick("minutes", "分钟之内"),
                "",
            ),
            Bound::RepeatSeconds => (
                self.pick("The same words again", "同样的话"),
                self.pick("seconds", "秒"),
                self.pick(
                    "For so long, the same text to the same receiver is refused.",
                    "在这段时间内，发给同一对象的相同内容会被拒绝。",
                ),
            ),
        }
    }
}
