use std::collections::HashSet;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use jiff::Timestamp;
use mia_domain::{
    CustomDuty, Duty, Fault, Gate, Item, ItemId, ItemState, Judge, Judgement, Round, Stage,
};

use super::Scene;
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, STRONG, Sign,
    TextSize as _, portrait, pt, radius, sign, spoken, window::words::joined,
};

/// How far the line is set in, so that its signs stand below the title of the item.
const INSET: Rems = pt(30.);

/// What others say about the work on an item: a sign for each duty in each round, and what they
/// found once the user opens it. Nothing as long as there are no judges or no work.
pub(super) fn draw_gate<F>(
    item: &Item,
    scene: &Scene,
    open_gates: &HashSet<ItemId>,
    toggle: F,
    cx: &App,
) -> Option<impl IntoElement + use<F>>
where
    F: Fn(ItemId, &mut Window, &mut App) + 'static,
{
    let gate = &item.part.as_ref()?.gate;
    if gate.duties().is_empty() || matches!(item.state(), ItemState::Planned | ItemState::Canceled)
    {
        return None;
    }
    let (l, p) = (cx.language(), cx.palette());
    let own = &scene.mission.terms.duties;
    let marks = marks(gate);
    let undecided = (gate.stage() == Stage::Undecided).then(|| l.lead_decides());
    let words = marks.iter();
    let words = words.map(|mark| format!("{} {}", mark.name(own, l), l.judged(mark.sign)));
    let words: Vec<_> = words.chain(undecided.map(str::to_owned)).collect();
    let small = || div().h_flex().flex_none().gap(pt(5.));
    let small = |stands, words: String| small().child(sign(stands, pt(11.), cx)).child(words);
    let shown = marks.iter().map(|mark| small(mark.sign, mark.name(own, l)));
    let undecided = undecided.map(|words| small(Sign::Waiting, words.into()));

    let id = item.id;
    // As long as nobody has said anything there is nothing to open.
    let has_more = gate
        .rounds()
        .iter()
        .any(|round| round.is_stuck() || round.judges().iter().any(|judge| judge.said.is_some()));
    let is_open = has_more && open_gates.contains(&id);
    let line = base::Button::new(("gate", item.number as usize))
        .accessibility_label(words.join(", "))
        .aria_expanded(is_open)
        .disabled(!has_more)
        .on_click(move |_, window, cx| toggle(id, window, cx))
        .keyboard_ring(cx)
        .justify_start()
        .self_start()
        .flex_wrap()
        .min_h(pt(22.))
        .gap_x(pt(10.))
        .px(pt(6.))
        .rounded(radius::CONTROL)
        .label()
        .text_color(p.soft)
        .when(has_more, |line| line.hover(|line| line.bg(p.hover)))
        .children(shown)
        .children(undecided);
    let rounds = gate.rounds().iter().enumerate().rev();
    let said = is_open.then(|| {
        div()
            .v_flex()
            .gap(pt(10.))
            .px(pt(6.))
            .pt(pt(4.))
            .pb(pt(6.))
            .children(rounds.flat_map(|(nth, round)| said(nth + 1, round, scene, cx)))
    });
    Some(
        div()
            .v_flex()
            .pl(INSET)
            .pr(pt(12.))
            .pb(pt(4.))
            .child(line)
            .children(said),
    )
}

/// How the work of a round stands with one of the duties that have to pass it.
pub(crate) struct Mark<'a> {
    pub duty: &'a Duty,
    /// Unless there has been only one.
    pub round: Option<usize>,
    pub sign: Sign,
}

pub(crate) fn marks(gate: &Gate) -> Vec<Mark<'_>> {
    let duties = gate.duties();
    let count = gate.rounds().len();
    let still_open = duties.iter().map(|duty| Mark {
        duty,
        round: None,
        sign: Sign::Planned,
    });
    if count == 0 {
        return still_open.collect();
    }
    let rounds = gate.rounds().iter().enumerate();
    let marks = rounds.flat_map(|(nth, round)| {
        let is_last = nth + 1 == count;
        duties.iter().filter_map(move |duty| {
            let judge = round.judges().iter().find(|judge| judge.duty == *duty);
            let sign = match judge.map(|judge| &judge.said) {
                Some(Some(said)) => sign_of(said),
                // Whoever had not said anything when the next round began does not any more.
                _ if !is_last => return None,
                Some(None) => Sign::AtWork,
                None => Sign::Planned,
            };
            let round = (count > 1).then_some(nth + 1);
            Some(Mark { duty, round, sign })
        })
    });
    marks.collect()
}

pub(crate) fn sign_of(said: &Judgement) -> Sign {
    match said.faults.is_empty() {
        true => Sign::Done,
        false => Sign::Failed,
    }
}

impl Mark<'_> {
    pub fn name(&self, own: &[CustomDuty], l: Language) -> String {
        let duty = l.duty(self.duty, own);
        match self.round {
            Some(nth) => format!("{duty} {}", l.round(nth)),
            None => duty.into(),
        }
    }
}

/// What everybody said in a round, and whether the work could not be joined.
pub(super) fn said(nth: usize, round: &Round, scene: &Scene, cx: &App) -> Vec<Div> {
    let (l, p) = (cx.language(), cx.palette());
    let judges = round.judges().iter().filter_map(|judge| {
        let said = judge.said.as_ref()?;
        Some(judgement(nth, judge, said, scene, cx))
    });
    let conflict = round.is_stuck().then(|| {
        let words = l.conflicts_with_the_branch();
        div().detail().text_color(p.soft).child(spoken(words))
    });
    conflict.into_iter().chain(judges).collect()
}

fn judgement(nth: usize, judge: &Judge, said: &Judgement, scene: &Scene, cx: &App) -> Div {
    let (l, p) = (cx.language(), cx.palette());
    let one = scene.everybody.find(judge.session);
    let own = &scene.mission.terms.duties;
    let name = match one {
        Some(one) => l.session(one.session, scene.workbench),
        None => l.duty(&judge.duty, own).to_string(),
    };
    let when = l.elapsed(Timestamp::now().duration_since(said.at));
    let about = joined([l.round(nth), l.judged(sign_of(said)).into(), when]);
    let head = div()
        .h_flex()
        .gap(pt(6.))
        .children(one.map(|one| portrait(one.portrait, pt(16.))))
        .child(div().flex_none().detail().font_weight(STRONG).child(name))
        .child(
            div()
                .min_w_0()
                .truncate()
                .label()
                .text_color(p.faint)
                .child(about),
        );
    let faults = said.faults.iter().map(|it| fault(it, cx));
    div()
        .v_flex()
        .gap(pt(4.))
        .child(head)
        .children(faults)
        .child(
            div()
                .detail()
                .text_color(p.soft)
                .child(spoken(said.checked.clone())),
        )
}

/// What is wrong, and where.
pub(crate) fn fault(fault: &Fault, cx: &App) -> Div {
    fault_line(fault, true, cx)
}

/// Like [`fault`], optionally omitting the leading failure sign when the card's headline already
/// carries it for a single fault.
pub(crate) fn fault_line(fault: &Fault, with_sign: bool, cx: &App) -> Div {
    let p = cx.palette();
    let place = fault.place.as_ref().map(|place| {
        let file = place.file.display();
        let place = match place.line {
            Some(line) => format!("{file}:{line}"),
            None => file.to_string(),
        };
        div().code().text_color(p.faint).child(spoken(place))
    });
    let mark = with_sign.then(|| {
        div()
            .flex_none()
            .pt(pt(3.))
            .child(sign(Sign::Failed, pt(11.), cx))
    });
    let words = div().v_flex().flex_1().min_w_0().detail();
    div()
        .flex()
        .gap(pt(6.))
        .children(mark)
        .child(words.child(spoken(fault.text.clone())).children(place))
}

impl Language {
    /// How the work stands with whoever judges it.
    pub(crate) fn judged(self, sign: Sign) -> &'static str {
        match sign {
            Sign::Done => self.passed_the_gate(),
            Sign::Failed => self.sent_back(),
            Sign::AtWork => self.being_judged(),
            _ => self.to_be_judged(),
        }
    }
}
