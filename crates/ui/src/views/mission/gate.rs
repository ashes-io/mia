use std::collections::HashSet;

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{
    CustomDuty, Duty, Fault, Gate, Item, ItemId, ItemState, Judge, Judgement, Mission, Round,
    SessionId, Stage,
};

use super::{Scene, members::opens};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, STRONG, Sign,
    TextSize as _,
    conversation::written,
    portrait, pt, radius, sign, spoken,
    window::{
        desk::{Desk, Panel},
        words::joined,
    },
};

#[derive(Clone)]
pub(crate) struct FaultTarget {
    pub desk: Entity<Desk>,
    pub mission: Mission,
    pub worker_with_worktree: Option<SessionId>,
}

/// How far the line is set in, so that its signs stand below the title of the item.
const INSET: Rems = pt(30.);

/// What others say about the work on an item: a sign for each duty in each round, and what they
/// found once the user opens it. Nothing as long as there are no judges or no work.
pub(super) fn draw_gate<F>(
    desk: &Entity<Desk>,
    item: &Item,
    worker_with_worktree: Option<SessionId>,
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
            .children(rounds.flat_map(|(nth, round)| {
                said(desk, nth + 1, round, worker_with_worktree, scene, cx)
            }))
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
pub(super) fn said(
    desk: &Entity<Desk>,
    nth: usize,
    round: &Round,
    worker_with_worktree: Option<SessionId>,
    scene: &Scene,
    cx: &App,
) -> Vec<Div> {
    let (l, p) = (cx.language(), cx.palette());
    let judges = round.judges().iter().filter_map(|judge| {
        let said = judge.said.as_ref()?;
        Some(judgement(
            desk,
            nth,
            judge,
            said,
            worker_with_worktree,
            scene,
            cx,
        ))
    });
    let conflict = round.is_stuck().then(|| {
        let words = l.conflicts_with_the_branch();
        div().detail().text_color(p.soft).child(spoken(words))
    });
    conflict.into_iter().chain(judges).collect()
}

fn judgement(
    desk: &Entity<Desk>,
    nth: usize,
    judge: &Judge,
    said: &Judgement,
    worker_with_worktree: Option<SessionId>,
    scene: &Scene,
    cx: &App,
) -> Div {
    let (l, p) = (cx.language(), cx.palette());
    let one = scene.everybody.find(judge.session);
    let own = &scene.mission.terms.duties;
    let name = match one {
        Some(one) => l.session(one.session, scene.workbench),
        None => l.duty(&judge.duty, own).to_string(),
    };
    let when = l.elapsed(scene.people.now.duration_since(said.at));
    let about = joined([l.round(nth), l.judged(sign_of(said)).into(), when]);
    let place = ElementId::NamedChild(
        ElementId::Uuid(judge.session.into()).into(),
        format!("judge-round-{nth}").into(),
    );
    let judge_button = base::Button::new(place.clone())
        .accessibility_label(name.clone())
        .on_click(opens(desk, judge.session, scene.mission))
        .keyboard_ring(cx)
        .h_flex()
        .flex_none()
        .gap(pt(6.))
        .px(pt(4.))
        .py(pt(1.))
        .rounded(radius::CONTROL)
        .hover(|it| it.bg(p.hover))
        .children(one.map(|one| portrait(one.portrait, pt(16.))))
        .child(div().flex_none().detail().font_weight(STRONG).child(name));
    let head = div().h_flex().gap(pt(6.)).child(judge_button).child(
        div()
            .min_w_0()
            .truncate()
            .label()
            .text_color(p.faint)
            .child(about),
    );
    let target = FaultTarget {
        desk: desk.clone(),
        mission: scene.mission.clone(),
        worker_with_worktree,
    };
    let id = |part: String| ElementId::NamedChild(place.clone().into(), part.into());
    let faults = said.faults.iter().enumerate();
    let faults =
        faults.map(|(which, it)| fault_line(id(format!("fault-{which}")), it, true, &target, cx));
    div()
        .v_flex()
        .gap(pt(4.))
        .child(head)
        .children(faults)
        .child(
            div()
                .detail()
                .text_color(p.soft)
                .child(written(id("checked".into()), said.checked.clone())),
        )
}

/// What is wrong, and where. A press on the place leads to the changes of whoever has written it.
pub(crate) fn fault_line(
    id: impl Into<ElementId>,
    fault: &Fault,
    with_sign: bool,
    target: &FaultTarget,
    cx: &App,
) -> Div {
    let p = cx.palette();
    let place = fault.place.as_ref().map(|place| {
        let file = place.file.display();
        let place_text = match place.line {
            Some(line) => format!("{file}:{line}"),
            None => file.to_string(),
        };
        let (copied, target) = (place_text.clone(), target.clone());
        base::Button::new(ElementId::Name(format!("fault-place:{place_text}").into()))
            .accessibility_label(place_text.clone())
            .on_click(move |event, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                if let Some(worker) = target.worker_with_worktree {
                    opens(&target.desk, worker, &target.mission)(event, window, cx);
                    target
                        .desk
                        .update(cx, |desk, cx| desk.open_side(Panel::Changes, cx));
                }
            })
            .keyboard_ring(cx)
            .self_start()
            .px(pt(3.))
            .mx(pt(-3.))
            .rounded(radius::CONTROL)
            .hover(|it| it.bg(p.hover))
            .code()
            .text_color(p.blue.text)
            .child(place_text)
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
        .child(words.child(written(id, fault.text.clone())).children(place))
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
