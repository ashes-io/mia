//! Safety caps on autonomous turns, message chains, daily usage and missions — each with high
//! defaults, an explicit `Unlimited` toggle, and one-click `Unlimited all` / `Reset defaults`.

use std::collections::HashMap;

use gpui_kit::{
    component::{Disableable as _, StyledExt as _},
    prelude::*,
    *,
};
use jiff::SignedDuration;
use mia_domain::{Limits, MissionLimits};

use super::{
    page::{group, page},
    words::{Problem, read_tokens, whole},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TextSize as _, button,
    form, hint,
    mission::{MissionBounds, change_missions, missions},
    pt, spoken, switch, text_field,
    window::desk::Desk,
};

const MAX_COUNT: u32 = 1_000_000_000;
const MAX_HOURS: u32 = 24 * 365 * 10;

pub fn open(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> AnyView {
    let limits = in_force(desk, cx);
    let desk_clone = desk.clone();
    cx.new(|cx| {
        cx.observe(&desk_clone, |_, _, cx| cx.notify()).detach();
        let fields = Bound::ALL.map(|bound| {
            let desk = desk.clone();
            let usual = bound.get(&Limits::default());
            let use_text = move |text: &str, cx: &mut App| {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    if bound.supports_unlimited() {
                        change(&desk, |limits| bound.set_unlimited(limits, true), cx);
                        return Ok(());
                    }
                    if let Some(usual) = usual {
                        change(&desk, |limits| bound.set(limits, usual), cx);
                        return Ok(());
                    }
                }
                let number = bound.read(trimmed)?;
                change(&desk, |limits| bound.set(limits, number), cx);
                Ok(())
            };
            let now = bound
                .get(&limits)
                .map_or_else(String::new, |it| it.to_string());
            let fallback = if bound.supports_unlimited() {
                String::new()
            } else {
                usual.map_or_else(String::new, |it| it.to_string())
            };
            let field = LiveText::new(now, fallback, use_text, window, cx);
            if bound.supports_unlimited() {
                let input = field.read(cx).input().clone();
                hint(&input, |l| l.unlimited(), window, cx);
            }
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
            desk: desk_clone,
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

fn change(desk: &Entity<Desk>, edit: impl FnOnce(&mut Limits), cx: &mut App) {
    let old = in_force(desk, cx);
    let mut limits = old.clone();
    edit(&mut limits);
    if limits != old {
        let value = serde_json::to_value(limits).expect("it consists of plain values");
        desk.update(cx, |desk, cx| desk.set(Limits::NAME, value, cx));
    }
}

struct Page {
    desk: Entity<Desk>,
    fields: [Entity<LiveText<Problem>>; Bound::ALL.len()],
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

    fn supports_unlimited(self) -> bool {
        !matches!(self, Self::PairMinutes | Self::RepeatSeconds)
    }

    fn get(self, limits: &Limits) -> Option<u32> {
        let number: i64 = match self {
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

    fn set(self, limits: &mut Limits, number: u32) {
        match self {
            Self::Sessions => limits.sessions = Some(number as usize),
            Self::Turns => limits.turns = Some(number),
            Self::Hops => limits.hops = Some(number),
            Self::PerPair => limits.per_pair = Some(number as usize),
            Self::PairMinutes => limits.pair_window = SignedDuration::from_mins(number.into()),
            Self::RepeatSeconds => limits.repeat_window = SignedDuration::from_secs(number.into()),
            Self::ReplyHours => {
                limits.reply_within = Some(SignedDuration::from_hours(number.into()))
            }
            Self::RunsADay => limits.runs_a_day = Some(number),
        }
    }

    fn set_unlimited(self, limits: &mut Limits, unlimited: bool) {
        let usual = Limits::default();
        match (self, unlimited) {
            (Self::Sessions, true) => limits.sessions = None,
            (Self::Sessions, false) => limits.sessions = usual.sessions.or(Some(16)),
            (Self::Turns, true) => limits.turns = None,
            (Self::Turns, false) => limits.turns = usual.turns.or(Some(10_000)),
            (Self::Hops, true) => limits.hops = None,
            (Self::Hops, false) => limits.hops = usual.hops.or(Some(5_000)),
            (Self::PerPair, true) => limits.per_pair = None,
            (Self::PerPair, false) => limits.per_pair = usual.per_pair.or(Some(1_000)),
            (Self::RunsADay, true) => limits.runs_a_day = None,
            (Self::RunsADay, false) => limits.runs_a_day = usual.runs_a_day.or(Some(1_000)),
            (Self::ReplyHours, true) => limits.reply_within = None,
            (Self::ReplyHours, false) => {
                limits.reply_within = usual.reply_within.or(Some(SignedDuration::from_hours(168)));
            }
            (Self::PairMinutes | Self::RepeatSeconds, _) => {}
        }
    }

    fn read(self, text: &str) -> Result<u32, Problem> {
        let (min, max) = match self {
            Self::Sessions | Self::Turns | Self::Hops | Self::PerPair | Self::RunsADay => {
                (1, MAX_COUNT)
            }
            Self::PairMinutes => (1, 24 * 60),
            Self::RepeatSeconds => (0, 60 * 60),
            Self::ReplyHours => (1, MAX_HOURS),
        };
        whole(text, min, max)
    }
}

impl Page {
    fn sync_fields(&self, limits: &Limits, window: &mut Window, cx: &mut App) {
        for bound in Bound::ALL {
            let shown = bound
                .get(limits)
                .map_or_else(String::new, |it| it.to_string());
            let input = self.fields[bound as usize].read(cx).input().clone();
            input.update(cx, |input, cx| input.set_value(shown, window, cx));
        }
        let tok_shown = limits
            .tokens_per_day
            .map_or_else(String::new, |it| it.to_string());
        let tok_input = self.tokens.read(cx).input().clone();
        tok_input.update(cx, |input, cx| input.set_value(tok_shown, window, cx));
    }

    fn apply_all(
        &mut self,
        limits: Limits,
        mission_limits: MissionLimits,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(&self.desk, |it| *it = limits.clone(), cx);
        change_missions(&self.desk, |m| m.limits = mission_limits.clone(), cx);
        self.sync_fields(&limits, window, cx);
        self.of_missions.update(cx, |bounds, cx| {
            bounds.set_limits(mission_limits, window, cx)
        });
        cx.notify();
    }

    fn toggle_bound(
        &mut self,
        bound: Bound,
        unlimited: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(
            &self.desk,
            |limits| bound.set_unlimited(limits, unlimited),
            cx,
        );
        let updated = in_force(&self.desk, cx);
        let shown = bound
            .get(&updated)
            .map_or_else(String::new, |it| it.to_string());
        let input = self.fields[bound as usize].read(cx).input().clone();
        input.update(cx, |input, cx| input.set_value(shown, window, cx));
        cx.notify();
    }

    fn toggle_tokens(&mut self, unlimited: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fallback = Limits::default().tokens_per_day.or(Some(500_000_000));
        let next = if unlimited { None } else { fallback };
        change(&self.desk, |limits| limits.tokens_per_day = next, cx);
        let shown = next.map_or_else(String::new, |it| it.to_string());
        let input = self.tokens.read(cx).input().clone();
        input.update(cx, |input, cx| input.set_value(shown, window, cx));
        cx.notify();
    }

    fn number(&self, bound: Bound, name: &'static str, disabled: bool, cx: &App) -> Div {
        let text = self.fields[bound as usize].read(cx);
        div()
            .w(pt(84.))
            .child(text_field(text.input(), name, cx).disabled(disabled))
    }

    fn problem(&self, bound: Bound, disabled: bool, l: Language, cx: &App) -> Option<SharedString> {
        if disabled {
            return None;
        }
        let text = self.fields[bound as usize].read(cx);
        text.problem().map(|problem| l.complaint(problem))
    }

    fn unlimited_switch(
        &self,
        id: impl Into<ElementId>,
        name: &str,
        is_unlimited: bool,
        l: Language,
        on_change: impl Fn(&mut Self, &bool, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = cx.palette();
        let toggle_label = format!("{}: {name}", l.unlimited());
        let control = switch(id, l.unlimited(), is_unlimited)
            .accessibility_label(toggle_label)
            .on_change(cx.listener(on_change));
        let label_color = match is_unlimited {
            true => p.ink,
            false => p.soft,
        };
        div()
            .h_flex()
            .gap(pt(6.))
            .ml(pt(4.))
            .child(control)
            .child(spoken(l.unlimited()).list().text_color(label_color))
    }

    /// A line with one number, what it counts, and an `Unlimited` switch where supported.
    fn line(&self, bound: Bound, limits: &Limits, l: Language, cx: &mut Context<Self>) -> FormLine {
        let (name, unit, hint) = l.bound(bound);
        let is_unlimited = bound.supports_unlimited() && bound.get(limits).is_none();
        let toggle = bound.supports_unlimited().then(|| {
            self.unlimited_switch(
                ElementId::Name(format!("unlimited-{name}").into()),
                name,
                is_unlimited,
                l,
                move |this, on, window, cx| this.toggle_bound(bound, *on, window, cx),
                cx,
            )
        });
        let field = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(self.number(bound, name, is_unlimited, cx))
            .child(words(unit, cx))
            .children(toggle);
        FormLine::new(name, field)
            .small()
            .hint(hint)
            .problem(self.problem(bound, is_unlimited, l, cx))
    }

    /// How many messages within how much time.
    fn pair(&self, limits: &Limits, l: Language, cx: &mut Context<Self>) -> FormLine {
        let (name, _, hint) = l.bound(Bound::PerPair);
        let (minutes, ..) = l.bound(Bound::PairMinutes);
        let is_unlimited = Bound::PerPair.get(limits).is_none();
        let toggle = self.unlimited_switch(
            ElementId::Name(format!("unlimited-{name}").into()),
            name,
            is_unlimited,
            l,
            |this, on, window, cx| this.toggle_bound(Bound::PerPair, *on, window, cx),
            cx,
        );
        let fields = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(around_fields(
                |messages, minutes| l.messages_within_minutes(messages, minutes),
                self.number(Bound::PerPair, name, is_unlimited, cx),
                self.number(Bound::PairMinutes, minutes, is_unlimited, cx),
                cx,
            ))
            .child(toggle);
        let problem = self.problem(Bound::PerPair, is_unlimited, l, cx);
        FormLine::new(name, fields)
            .small()
            .hint(hint)
            .problem(problem.or_else(|| self.problem(Bound::PairMinutes, is_unlimited, l, cx)))
    }

    /// How much a bot may use.
    fn tokens(&self, limits: &Limits, l: Language, cx: &mut Context<Self>) -> FormLine {
        let name = l.tokens_per_day();
        let is_unlimited = limits.tokens_per_day.is_none();
        let toggle = self.unlimited_switch(
            ElementId::Name(format!("unlimited-{name}").into()),
            name,
            is_unlimited,
            l,
            |this, on, window, cx| this.toggle_tokens(*on, window, cx),
            cx,
        );
        let text = self.tokens.read(cx);
        let field = div()
            .h_flex()
            .flex_wrap()
            .gap(pt(8.))
            .child(
                div()
                    .w(pt(112.))
                    .child(text_field(text.input(), name, cx).disabled(is_unlimited)),
            )
            .child(words(l.unit_tokens(), cx))
            .child(toggle);
        FormLine::new(name, field)
            .small()
            .hint(l.when_a_bot_has_used_up_its_day())
            .note(Some(
                spoken(l.which_tokens_are_counted())
                    .label()
                    .text_color(cx.palette().faint),
            ))
            .problem(
                (!is_unlimited)
                    .then(|| text.problem().map(|problem| l.complaint(problem)))
                    .flatten(),
            )
    }
}

/// A sentence around two fields, in the order in which the language has them.
fn around_fields(say: impl Fn(&str, &str) -> String, one: Div, other: Div, cx: &App) -> Div {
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
        let current = in_force(&self.desk, cx);
        let current_missions = missions(&self.desk, cx).limits;
        let all_unlimited =
            current == Limits::unlimited() && current_missions == MissionLimits::unlimited();
        let all_default =
            current == Limits::default() && current_missions == MissionLimits::default();

        let unlimited_btn = button("unlimited-all", l.unlimited_all())
            .disabled(all_unlimited)
            .on_click(cx.listener(|this, _, window, cx| {
                this.apply_all(Limits::unlimited(), MissionLimits::unlimited(), window, cx);
            }));
        let reset_btn = button("reset-default-limits", l.reset_default_limits())
            .disabled(all_default)
            .on_click(cx.listener(|this, _, window, cx| {
                this.apply_all(Limits::default(), MissionLimits::default(), window, cx);
            }));

        let by_themselves = [
            self.line(Bound::Sessions, &current, l, cx),
            self.tokens(&current, l, cx),
            self.line(Bound::RunsADay, &current, l, cx),
        ];
        let among_bots = [
            self.line(Bound::Turns, &current, l, cx),
            self.line(Bound::Hops, &current, l, cx),
            self.pair(&current, l, cx),
        ];
        let messages = [
            self.line(Bound::RepeatSeconds, &current, l, cx),
            self.line(Bound::ReplyHours, &current, l, cx),
        ];
        page(l.limits(), l.about_limits())
            .actions([
                unlimited_btn.into_any_element(),
                reset_btn.into_any_element(),
            ])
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
