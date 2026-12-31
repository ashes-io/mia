use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{Course, Duty, Item, ItemState, Presence, Scope, Stage};

use super::{
    MissionView, Scene,
    gate::{marks, said},
    members::opens,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, STRONG, Sign, Surfaces as _,
    TextSize as _, mission::One, portrait, pt, radius, sign, spoken, team::duty_tag,
    window::words::joined,
};

/// How wide the left rail with the timeline signs and vertical connector line is.
const RAIL: Rems = pt(32.);

impl MissionView {
    /// The milestones one after the other on a vertical line. Above them stands who leads now, with
    /// what whoever led before has left behind. The first one to lead is found among the members.
    pub(super) fn milestones(&self, scene: &Scene, cx: &Context<Self>) -> Div {
        let course = scene.workbench.course(scene.mission);
        let milestones: Vec<_> = scene.workbench.milestones_of(scene.mission).collect();
        let goal = scene
            .workbench
            .item(scene.mission.terms.goal)
            .filter(|goal| goal.scope() == Some(Scope::Goal) && !milestones.is_empty());
        let has_goal_step = goal.is_some_and(|goal| {
            matches!(course, Some(Course::Goal))
                || goal
                    .part
                    .as_ref()
                    .is_some_and(|part| !part.gate.rounds().is_empty())
        });
        let lead = scene
            .everybody
            .lead
            .as_ref()
            .filter(|lead| {
                let member = scene.mission.member(lead.session.id);
                member.is_some_and(|member| member.takes_over.is_some())
            })
            .map(|lead| self.lead_card(lead, scene, cx));
        let lead = lead.map(|card| div().pl(RAIL).pb(pt(4.)).child(card));
        let total_nodes = milestones.len() + usize::from(has_goal_step);
        let rows = milestones.iter().enumerate().map(|(index, milestone)| {
            let is_last = index + 1 == total_nodes;
            let is_current =
                matches!(course, Some(Course::Milestone(active)) if active.id == milestone.id);
            self.milestone(index + 1, milestone, is_current, is_last, scene, cx)
        });
        let goal_step = goal.filter(|_| has_goal_step).map(|goal| {
            self.goal_milestone(
                milestones.len() + 1,
                goal,
                course == Some(Course::Goal),
                scene,
                cx,
            )
        });
        let empty = (milestones.is_empty() && !has_goal_step)
            .then(|| super::group_label(cx.language().goal_is_not_divided(), None, cx));
        div()
            .v_flex()
            .gap(pt(10.))
            .children(lead)
            .children(rows)
            .children(goal_step)
            .children(empty)
    }

    fn lead_card(&self, lead: &One, scene: &Scene, cx: &App) -> impl IntoElement + use<> {
        let (l, p) = (cx.language(), cx.palette());
        let session = lead.session;
        let own = &scene.mission.terms.duties;
        let name = l.session(session, scene.workbench);
        let (tile, runs) = l.runs_on(&session.agent, &scene.people);
        let previous = scene
            .mission
            .member(session.id)
            .and_then(|member| member.takes_over)
            .and_then(|old| scene.workbench.session(old))
            .map(|old| l.took_over_from(&l.session(old, scene.workbench)));
        let second = joined([Some(runs), previous].into_iter().flatten());
        let stands = Sign::of(Presence::of(&session.state, scene.people.now));
        let left_behind = scene.mission.left_behind.trim();
        let note = (!left_behind.is_empty()).then(|| {
            spoken(left_behind.to_owned())
                .detail()
                .line_height(relative(1.45))
                .text_color(p.soft)
        });
        let spoken_label = joined(
            [
                Some(name.clone()),
                Some(second.clone()),
                (!left_behind.is_empty()).then(|| left_behind.to_owned()),
            ]
            .into_iter()
            .flatten(),
        );
        let head = div()
            .h_flex()
            .w_full()
            .gap(pt(10.))
            .child(portrait(lead.portrait, pt(28.)))
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(pt(1.))
                    .child(
                        div()
                            .h_flex()
                            .gap(pt(6.))
                            .child(div().truncate().list().font_weight(STRONG).child(name))
                            .child(duty_tag(&Duty::Lead, own, cx)),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap(pt(6.))
                            .label()
                            .text_color(p.faint)
                            .children(tile.map(|tile| crate::agent_tile(tile, pt(13.))))
                            .child(spoken(second).min_w_0().truncate()),
                    ),
            )
            .children(stands.map(|it| sign(it, pt(14.), cx)));
        base::Button::new("active-lead")
            .accessibility_label(spoken_label)
            .on_click(opens(&self.desk, session.id, scene.mission))
            .keyboard_ring(cx)
            .v_flex()
            .w_full()
            .items_start()
            .justify_start()
            .gap(pt(8.))
            .px(pt(13.))
            .py(pt(11.))
            .card(cx)
            .text_color(p.ink)
            .child(head)
            .children(note)
    }

    fn milestone(
        &self,
        nth: usize,
        milestone: &Item,
        is_current: bool,
        is_last: bool,
        scene: &Scene,
        cx: &Context<Self>,
    ) -> Div {
        let (l, p) = (cx.language(), cx.palette());
        let sub_items: Vec<_> = scene
            .workbench
            .parts_of(self.mission)
            .filter(|item| {
                item.scope()
                    == Some(Scope::Work {
                        milestone: Some(milestone.id),
                    })
            })
            .collect();
        let active_items: Vec<_> = sub_items
            .iter()
            .copied()
            .filter(|item| *item.state() != ItemState::Canceled)
            .collect();
        let done = active_items
            .iter()
            .filter(|item| *item.state() == ItemState::Done)
            .count();
        let how_far = match (milestone.state(), active_items.len()) {
            (_, 0) => None,
            (ItemState::Planned, all) => Some(l.items_in_milestone(all)),
            (_, all) => Some(l.parts_done(all, done)),
        };
        let state_sign: Sign = milestone.state().into();
        let state_sign = match is_current && state_sign == Sign::Planned {
            true => Sign::AtWork,
            false => state_sign,
        };
        let show_body = is_current
            || sub_items.iter().any(|item| {
                matches!(item.state(), ItemState::NeedsYou(_)) || self.open_gates.contains(&item.id)
            });
        let title = format!("{nth}  {}", milestone.title);
        let (whole_head, whole_said) = self.whole_gate(milestone, scene, cx);
        let head = div()
            .h_flex()
            .flex_wrap()
            .min_h(pt(42.))
            .px(pt(14.))
            .py(pt(6.))
            .gap(pt(8.))
            .child(
                spoken(title)
                    .text_size(pt(13.5))
                    .font_weight(STRONG)
                    .text_color(p.ink),
            )
            .children(how_far.map(|words| spoken(words).second().text_color(p.faint)))
            .child(div().flex_1())
            .children(whole_head);
        let body = show_body.then(|| {
            div()
                .v_flex()
                .pb(pt(6.))
                .children(sub_items.into_iter().map(|item| self.item(item, scene, cx)))
        });
        timeline_node(
            state_sign,
            is_last,
            div()
                .v_flex()
                .card(cx)
                .child(head)
                .children(whole_said)
                .children(body),
            cx,
        )
    }

    fn goal_milestone(
        &self,
        nth: usize,
        goal: &Item,
        is_current: bool,
        scene: &Scene,
        cx: &Context<Self>,
    ) -> Div {
        let p = cx.palette();
        let stage = goal.part.as_ref().map(|part| part.gate.stage());
        let state_sign = match stage {
            Some(Stage::Passed) => Sign::Done,
            Some(Stage::SentBack | Stage::Undecided) => Sign::Failed,
            _ if is_current => Sign::AtWork,
            _ => Sign::Planned,
        };
        let title = format!("{nth}  {}", goal.title);
        let (whole_head, whole_said) = self.whole_gate(goal, scene, cx);
        let head = div()
            .h_flex()
            .flex_wrap()
            .min_h(pt(42.))
            .px(pt(14.))
            .py(pt(6.))
            .gap(pt(8.))
            .child(
                spoken(title)
                    .text_size(pt(13.5))
                    .font_weight(STRONG)
                    .text_color(p.ink),
            )
            .child(div().flex_1())
            .children(whole_head);
        timeline_node(
            state_sign,
            true,
            div().v_flex().card(cx).child(head).children(whole_said),
            cx,
        )
    }

    /// How the whole milestone or goal stands at its gate, with expandable judgements once handed in.
    fn whole_gate(
        &self,
        item: &Item,
        scene: &Scene,
        cx: &Context<Self>,
    ) -> (Option<AnyElement>, Option<Div>) {
        let Some(gate) = item.part.as_ref().map(|part| &part.gate) else {
            return (None, None);
        };
        if gate.duties().is_empty() {
            return (None, None);
        }
        let (l, p) = (cx.language(), cx.palette());
        let own = &scene.mission.terms.duties;
        if gate.rounds().is_empty() {
            let names: Vec<_> = gate
                .duties()
                .iter()
                .map(|duty| l.duty(duty, own).to_string())
                .collect();
            let summary = l.whole_milestone_gate(&l.list(&names));
            let label = spoken(summary).label().text_color(p.faint);
            return (Some(label.into_any_element()), None);
        }
        let marks = marks(gate);
        let words: Vec<_> = marks
            .iter()
            .map(|mark| format!("{} {}", mark.name(own, l), l.judged(mark.sign)))
            .collect();
        let chips = marks.iter().map(|mark| {
            div()
                .h_flex()
                .flex_none()
                .gap(pt(5.))
                .child(sign(mark.sign, pt(11.), cx))
                .child(mark.name(own, l))
        });
        let has_more = gate.rounds().iter().any(|round| {
            round.is_stuck() || round.judges().iter().any(|judge| judge.said.is_some())
        });
        let id = item.id;
        let is_open = has_more && self.open_gates.contains(&id);
        let button = base::Button::new(("whole-gate", item.number as usize))
            .accessibility_label(words.join(", "))
            .aria_expanded(is_open)
            .disabled(!has_more)
            .on_click(cx.listener(move |view, _, _, cx| {
                if !view.open_gates.remove(&id) {
                    view.open_gates.insert(id);
                }
                cx.notify();
            }))
            .keyboard_ring(cx)
            .justify_start()
            .flex_wrap()
            .min_h(pt(22.))
            .gap_x(pt(10.))
            .px(pt(6.))
            .rounded(radius::CONTROL)
            .label()
            .text_color(p.soft)
            .when(has_more, |line| line.hover(|line| line.bg(p.hover)))
            .children(chips);
        let details = is_open.then(|| {
            let rounds = gate.rounds().iter().enumerate().rev();
            let worker_with_worktree = scene
                .workbench
                .workers(item.id)
                .rfind(|session| session.worktree.is_some())
                .map(|session| session.id);
            div()
                .v_flex()
                .gap(pt(8.))
                .px(pt(14.))
                .pb(pt(8.))
                .children(rounds.flat_map(|(nth, round)| {
                    said(&self.desk, nth + 1, round, worker_with_worktree, scene, cx)
                }))
        });
        (Some(button.into_any_element()), details)
    }
}

fn timeline_node(state_sign: Sign, is_last: bool, card: Div, cx: &App) -> Div {
    let line = (!is_last).then(|| {
        div()
            .absolute()
            .left(pt(14.5))
            .top(pt(33.))
            .bottom(pt(-12.))
            .w(pt(1.))
            .bg(cx.palette().strong_line)
    });
    div()
        .relative()
        .pl(RAIL)
        .child(
            div()
                .absolute()
                .left(pt(7.))
                .top(pt(13.))
                .child(sign(state_sign, pt(16.), cx)),
        )
        .children(line)
        .child(card)
}
