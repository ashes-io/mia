//! What keeps bots from talking forever and from doing too much at once.

use std::collections::HashMap;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::SignedDuration;
use mia_domain::{Limits, MissionLimits};

use super::{
    page::{group, page},
    words::{Problem, read_tokens, whole},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TextSize as _, form,
    hint,
    mission::{MissionBounds, change_missions, missions},
    pt, spoken, text_field,
    window::desk::Desk,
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
                    text => Some(bound.read(text)?),
                };
                change(&desk, |limits| bound.set(limits, number), cx);
                Ok(())
            };
            let now = bound
                .get(&limits)
                .map(|it| it.to_string())
                .unwrap_or_default();
            let usual = usual.map(|it| it.to_string()).unwrap_or_default();
            let field = LiveText::new(now, usual, use_text, window, cx);
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        });
        let tokens = {
            let desk = desk.clone();
            let use_text = move |text: &str, cx: &mut App| {
                let tokens = read_tokens(text)?;
                change(&desk, |limits| limits.tokens_per_day = tokens, cx);
                Ok(())
            };
            let now = limits.tokens_per_day.map(|it| it.to_string());
            let field = LiveText::new(now.unwrap_or_default(), "", use_text, window, cx);
            let input = field.read(cx).input().clone();
            hint(&input, |l| l.no_limit(), window, cx);
            field
        };
        cx.observe(&tokens, |_, _, cx| cx.notify()).detach();
        let of_missions = {
            let limits = missions(desk, cx).limits;
            let desk = desk.clone();
            let keep = move |limits: &MissionLimits, cx: &mut App| {
                change_missions(&desk, |missions| missions.limits.clone_from(limits), cx);
            };
            MissionBounds::new(limits, keep, window, cx)
        };
        Page {
            fields,
            tokens,
            of_missions,
        }
    })
    .into()
}

/// The limits as the user has left them.
fn in_force(desk: &Entity<Desk>, cx: &App) -> Limits {
    desk.read(cx).part(Limits::NAME)
}

fn change(desk: &Entity<Desk>, change: impl FnOnce(&mut Limits), cx: &mut App) {
    let old = in_force(desk, cx);
    let mut limits = old.clone();
    change(&mut limits);
    if limits != old {
        let value = serde_json::to_value(limits).expect("it consists of plain values");
        desk.update(cx, |desk, cx| desk.set(Limits::NAME, value, cx));
    }
}

struct Page {
    fields: [Entity<LiveText<Problem>>; Bound::ALL.len()],
    /// The only one that need not be there.
    tokens: Entity<LiveText<Problem>>,
    of_missions: Entity<MissionBounds>,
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
    ReplyHours,
}

impl Bound {
    pub const ALL: [Self; 8] = [
        Self::Sessions,
        Self::Turns,
        Self::Hops,
        Self::PerPair,
        Self::PairMinutes,
        Self::RepeatSeconds,
        Self::RunsADay,
        Self::ReplyHours,
    ];

    fn get(self, limits: &Limits) -> Option<u32> {
        let number = match self {
            Self::Sessions => limits.sessions? as i64,
            Self::Turns => limits.turns?.into(),
            Self::Hops => limits.hops?.into(),
            Self::PerPair => limits.per_pair? as i64,
            Self::PairMinutes => limits.pair_window.as_mins(),
            Self::RepeatSeconds => limits.repeat_window.as_secs(),
            Self::ReplyHours => limits.reply_within?.as_hours(),
            Self::RunsADay => limits.runs_a_day?.into(),
        };
        Some(number.try_into().unwrap_or(u32::MAX))
    }

    fn set(self, limits: &mut Limits, number: Option<u32>) {
        match self {
            Self::Sessions => limits.sessions = number.map(|n| n as usize),
            Self::Turns => limits.turns = number,
            Self::Hops => limits.hops = number,
            Self::PerPair => limits.per_pair = number.map(|n| n as usize),
            Self::PairMinutes => {
                if let Some(n) = number {
                    limits.pair_window = SignedDuration::from_mins(n.into());
                }
            }
            Self::RepeatSeconds => {
                if let Some(n) = number {
                    limits.repeat_window = SignedDuration::from_secs(n.into());
                }
            }
            Self::ReplyHours => {
                limits.reply_within = number.map(|n| SignedDuration::from_hours(n.into()));
            }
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
            Self::ReplyHours => (1, 24 * 30),
        };
        whole(text, min, max)
    }
}

impl Page {
    fn number(&self, bound: Bound, name: &'static str, cx: &App) -> Div {
        let text = self.fields[bound as usize].read(cx);
        div().w(pt(60.)).child(text_field(text.input(), name, cx))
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
            .gap(pt(6.))
            .child(self.number(bound, name, cx))
            .child(words(unit, cx));
        FormLine::new(name, field)
            .small()
            .hint(hint)
            .problem(self.problem(bound, l, cx))
    }

    /// How many messages within how much time.
    fn pair(&self, l: Language, cx: &App) -> FormLine {
        let (name, _, hint) = l.bound(Bound::PerPair);
        let (minutes, ..) = l.bound(Bound::PairMinutes);
        let fields = around_fields(
            |messages, minutes| l.messages_within_minutes(messages, minutes),
            self.number(Bound::PerPair, name, cx),
            self.number(Bound::PairMinutes, minutes, cx),
            cx,
        );
        let problem = self.problem(Bound::PerPair, l, cx);
        FormLine::new(name, fields)
            .small()
            .hint(hint)
            .problem(problem.or_else(|| self.problem(Bound::PairMinutes, l, cx)))
    }

    /// How much a bot may use.
    fn tokens(&self, l: Language, cx: &App) -> FormLine {
        let text = self.tokens.read(cx);
        let name = l.tokens_per_day();
        let field = div()
            .h_flex()
            .gap(pt(6.))
            .child(div().w(pt(100.)).child(text_field(text.input(), name, cx)))
            .child(words(l.unit_tokens(), cx));
        FormLine::new(name, field)
            .small()
            .hint(l.when_a_bot_has_used_up_its_day())
            .note(Some(
                spoken(l.which_tokens_are_counted())
                    .label()
                    .text_color(cx.palette().faint),
            ))
            .problem(text.problem().map(|problem| l.complaint(problem)))
    }
}

/// A sentence around two fields, in the order in which the language has them.
fn around_fields(say: impl Fn(&str, &str) -> String, one: Div, other: Div, cx: &App) -> Div {
    // Marks that no text has in it.
    const FIELDS: [char; 2] = ['\u{E000}', '\u{E001}'];
    let [first, second] = FIELDS.map(String::from);
    let mut fields = FIELDS
        .into_iter()
        .zip([one, other])
        .collect::<HashMap<_, _>>();
    let mut line = div().h_flex().flex_wrap().gap(pt(6.));
    for part in say(&first, &second).split_inclusive(FIELDS) {
        let before = part.trim_end_matches(FIELDS).trim();
        if !before.is_empty() {
            line = line.child(words(before.to_owned(), cx));
        }
        let field = part
            .chars()
            .next_back()
            .and_then(|mark| fields.remove(&mark));
        line = line.children(field);
    }
    line
}

fn words(words: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .list()
        .text_color(cx.palette().soft)
        .child(words.into())
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let by_themselves = [
            self.line(Bound::Sessions, l, cx),
            self.tokens(l, cx),
            self.line(Bound::RunsADay, l, cx),
        ];
        let among_bots = [
            self.line(Bound::Turns, l, cx),
            self.line(Bound::Hops, l, cx),
            self.pair(l, cx),
        ];
        let messages =
            [Bound::RepeatSeconds, Bound::ReplyHours].map(|bound| self.line(bound, l, cx));
        page(l.limits(), l.about_limits())
            .left([
                group(l.how_much_they_do(), form(by_themselves, cx)),
                group(l.missions(), self.of_missions.clone()).about(l.at_a_limit_of_a_mission()),
            ])
            .right([
                group(l.among_bots(), form(among_bots, cx)).about(l.at_one_of_these_limits()),
                group(l.messages(), form(messages, cx)),
            ])
    }
}

impl Language {
    pub(super) fn tokens_per_day(self) -> &'static str {
        self.what_a_bot_uses()
    }

    /// What a bound is called, what stands after its number if that is all, and what it is for.
    pub(super) fn bound(self, bound: Bound) -> (&'static str, &'static str, &'static str) {
        match bound {
            Bound::Sessions => (
                self.sessions_at_once(),
                self.sessions(),
                self.you_are_always_answered(),
            ),
            Bound::RunsADay => (
                self.runs_of_an_automation(),
                self.in_a_day(),
                self.which_wakes_are_counted(),
            ),
            Bound::Turns => (
                self.turns_without_you(),
                self.turns(),
                self.how_much_follows_one_word(),
            ),
            Bound::Hops => (
                self.messages_in_a_row(),
                self.unit_messages(),
                self.messages_because_of_messages(),
            ),
            Bound::PerPair => (
                self.between_the_same_two(),
                "",
                self.messages_among_agents(),
            ),
            Bound::PairMinutes => (self.label_minutes(), "", ""),
            Bound::RepeatSeconds => (
                self.the_same_words_again(),
                self.unit_seconds(),
                self.how_long_repeats_are_refused(),
            ),
            Bound::ReplyHours => (
                self.waiting_for_a_reply(),
                self.unit_hours(),
                self.when_no_answer_came(),
            ),
        }
    }
}
