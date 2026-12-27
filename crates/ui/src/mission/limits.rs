use gpui_kit::{component::StyledExt as _, prelude::*, *};
use jiff::SignedDuration;
use mia_domain::MissionLimits;

use crate::{
    ActiveLanguage as _, ActivePalette as _, FormLine, Language, LiveText, TextSize as _, form,
    hint, pt, spoken, switch, text_field,
    views::settings::{Problem, read_tokens, whole},
};

type Keep = Box<dyn Fn(&MissionLimits, &mut App)>;

const MAX_COUNT: u32 = 1_000_000_000;
const MAX_HOURS: u32 = 24 * 365 * 10;

/// The fields for how far a mission goes before it asks the user. Each cap can be set to an
/// explicit number or toggled to `Unlimited`.
pub struct MissionBounds {
    limits: MissionLimits,
    fields: [(Bound, Entity<LiveText<Problem>>); Bound::ALL.len()],
    keep: Keep,
}

#[derive(Clone, Copy, PartialEq)]
enum Bound {
    Members,
    Turns,
    Tokens,
    Hours,
}

impl Bound {
    const ALL: [Self; 4] = [Self::Members, Self::Turns, Self::Tokens, Self::Hours];

    /// `None` is unlimited.
    fn get(self, limits: &MissionLimits) -> Option<u64> {
        match self {
            Self::Members => limits.members.map(|it| it as u64),
            Self::Turns => limits.turns.map(u64::from),
            Self::Tokens => limits.tokens,
            Self::Hours => limits.time.map(|it| it.as_hours().unsigned_abs()),
        }
    }

    fn set_unlimited(self, limits: &mut MissionLimits, unlimited: bool) {
        let usual = MissionLimits::default();
        match (self, unlimited) {
            (Self::Members, true) => limits.members = None,
            (Self::Members, false) => limits.members = usual.members.or(Some(16)),
            (Self::Turns, true) => limits.turns = None,
            (Self::Turns, false) => limits.turns = usual.turns.or(Some(10_000)),
            (Self::Tokens, true) => limits.tokens = None,
            (Self::Tokens, false) => limits.tokens = usual.tokens.or(Some(100_000_000)),
            (Self::Hours, true) => limits.time = None,
            (Self::Hours, false) => {
                limits.time = usual.time.or(Some(SignedDuration::from_hours(168)));
            }
        }
    }

    /// Takes over what the user has written.
    fn read(self, text: &str, limits: &mut MissionLimits) -> Result<(), Problem> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.set_unlimited(limits, true);
            return Ok(());
        }
        match self {
            Self::Members => limits.members = Some(whole(trimmed, 1, MAX_COUNT)? as usize),
            Self::Turns => limits.turns = Some(whole(trimmed, 1, MAX_COUNT)?),
            Self::Tokens => limits.tokens = read_tokens(trimmed)?,
            Self::Hours => {
                limits.time = Some(SignedDuration::from_hours(
                    whole(trimmed, 1, MAX_HOURS)?.into(),
                ));
            }
        }
        Ok(())
    }
}

impl MissionBounds {
    /// `keep` gets the limits with every change that makes sense.
    pub fn new(
        limits: MissionLimits,
        keep: impl Fn(&MissionLimits, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let fields = Bound::ALL.map(|bound| {
                let this = cx.weak_entity();
                let use_text = move |text: &str, cx: &mut App| {
                    let read = |it: &mut Self, cx: &mut Context<Self>| it.read(bound, text, cx);
                    this.update(cx, read).unwrap_or(Ok(()))
                };
                let written = |limits: &_| bound.get(limits).map(|it| it.to_string());
                let now = written(&limits).unwrap_or_default();
                let field = LiveText::new(now, "", use_text, window, cx);
                let input = field.read(cx).input().clone();
                hint(&input, |l| l.unlimited(), window, cx);
                cx.observe(&field, |_, _, cx| cx.notify()).detach();
                (bound, field)
            });
            Self {
                limits,
                fields,
                keep: Box::new(keep),
            }
        })
    }

    /// Replaces the displayed limits at once (used by `Unlimited all` and `Reset defaults`).
    pub fn set_limits(
        &mut self,
        limits: MissionLimits,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.limits = limits;
        for (bound, field) in &self.fields {
            let shown = bound
                .get(&self.limits)
                .map_or_else(String::new, |it| it.to_string());
            let input = field.read(cx).input().clone();
            input.update(cx, |input, cx| input.set_value(shown, window, cx));
        }
        cx.notify();
    }

    fn toggle_unlimited(
        &mut self,
        bound: Bound,
        unlimited: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.limits.clone();
        bound.set_unlimited(&mut next, unlimited);
        if next != self.limits {
            self.limits = next;
            if let Some((_, field)) = self.fields.iter().find(|(b, _)| *b == bound) {
                let shown = bound
                    .get(&self.limits)
                    .map_or_else(String::new, |it| it.to_string());
                let input = field.read(cx).input().clone();
                input.update(cx, |input, cx| input.set_value(shown, window, cx));
            }
            (self.keep)(&self.limits, cx);
            cx.notify();
        }
    }

    fn read(&mut self, bound: Bound, text: &str, cx: &mut Context<Self>) -> Result<(), Problem> {
        let mut limits = self.limits.clone();
        bound.read(text, &mut limits)?;
        if limits != self.limits {
            self.limits = limits;
            (self.keep)(&self.limits, cx);
            cx.notify();
        }
        Ok(())
    }
}

impl Render for MissionBounds {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let lines = self.fields.iter().map(|(bound, field)| {
            let bound = *bound;
            let (name, unit, hint) = l.mission_bound(bound);
            let is_unlimited = bound.get(&self.limits).is_none();
            let text = field.read(cx);
            let width = if bound == Bound::Tokens { 112. } else { 84. };
            let p = cx.palette();
            let unit_el = div().list().text_color(p.soft).child(unit);
            let toggle_label = format!("{}: {name}", l.unlimited());
            let toggle_switch = switch(
                ElementId::Name(format!("unlimited-mission-{name}").into()),
                l.unlimited(),
                is_unlimited,
            )
            .accessibility_label(toggle_label)
            .on_change(cx.listener(move |this, on: &bool, window, cx| {
                this.toggle_unlimited(bound, *on, window, cx);
            }));
            let label_color = match is_unlimited {
                true => p.ink,
                false => p.soft,
            };
            let toggle = div()
                .h_flex()
                .gap(pt(6.))
                .ml(pt(4.))
                .child(toggle_switch)
                .child(spoken(l.unlimited()).list().text_color(label_color));
            let control = div()
                .h_flex()
                .flex_wrap()
                .gap(pt(8.))
                .child(
                    div()
                        .w(pt(width))
                        .child(text_field(text.input(), name, cx).disabled(is_unlimited)),
                )
                .child(unit_el)
                .child(toggle);
            let line = FormLine::new(name, control).small().hint(hint);
            line.problem(
                (!is_unlimited)
                    .then(|| text.problem().map(|problem| l.complaint(problem)))
                    .flatten(),
            )
        });
        form(lines, cx)
    }
}

impl Language {
    /// What a bound is called, what stands after its number, and what it is for.
    fn mission_bound(self, bound: Bound) -> (&'static str, &'static str, &'static str) {
        match bound {
            Bound::Members => (
                self.members_at_once(),
                self.unit_members(),
                self.other_members_wait(),
            ),
            Bound::Turns => (
                self.turns_of_a_mission(),
                self.turns(),
                self.whose_turns_count(),
            ),
            Bound::Tokens => (
                self.tokens_of_a_mission(),
                self.unit_tokens(),
                self.which_tokens_count(),
            ),
            Bound::Hours => (
                self.time_of_a_mission(),
                self.unit_hours(),
                self.when_that_time_begins(),
            ),
        }
    }

    pub fn mission_bounds(self) -> [&'static str; Bound::ALL.len()] {
        Bound::ALL.map(|bound| self.mission_bound(bound).0)
    }
}
