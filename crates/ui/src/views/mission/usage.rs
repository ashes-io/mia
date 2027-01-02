use std::cmp::Reverse;

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{AgentId, Duty};
use mia_language::rounded;

use super::{MissionView, Scene, group_label, meter};
use crate::{
    ActiveLanguage as _, ActivePalette as _, TextSize as _, agent_tile, choice, colors::agent_bar,
    pt, team::duty_tag,
};

/// By what the user sees the tokens added up.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum By {
    Agent,
    Duty,
}

impl MissionView {
    /// What everybody has used together, for each agent or for each duty.
    pub(super) fn usage(&self, scene: &Scene, cx: &mut Context<Self>) -> Div {
        let l = cx.language();
        let view = cx.entity();
        let by = choice(
            "usage-by",
            [l.usage_by_agent(), l.usage_by_duty()],
            match self.usage_by {
                By::Agent => 0,
                By::Duty => 1,
            },
            move |nth, _, cx| {
                view.update(cx, |view, cx| {
                    view.usage_by = [By::Agent, By::Duty][nth];
                    cx.notify();
                });
            },
            cx,
        );
        let head = group_label(l.what_it_has_used(), None, cx)
            .justify_between()
            .child(by);
        let rows: Vec<_> = match self.usage_by {
            By::Agent => sums(scene, |one| &one.session.agent.agent)
                .into_iter()
                .map(|(agent, tokens)| by_agent(agent, tokens, scene, cx))
                .collect(),
            By::Duty => sums(scene, |one| one.duty)
                .into_iter()
                .map(|(duty, tokens)| by_duty(duty, tokens, scene, cx))
                .collect(),
        };
        div().v_flex().gap(pt(2.)).child(head).children(rows)
    }
}

/// What those have used together who have the same `key`, the most first.
fn sums<'s, K: PartialEq>(
    scene: &'s Scene,
    key: impl Fn(&'s crate::mission::One<'s>) -> &'s K,
) -> Vec<(&'s K, u64)> {
    let used = scene.mission.used();
    let mut sums: Vec<(&K, u64)> = Vec::new();
    for one in scene.everybody.all() {
        let (key, tokens) = (key(one), used.tokens_of(one.session.id));
        match sums.iter_mut().find(|(known, _)| *known == key) {
            Some((_, sum)) => *sum += tokens,
            None => sums.push((key, tokens)),
        }
    }
    sums.sort_by_key(|(_, tokens)| Reverse(*tokens));
    sums
}

fn by_agent(agent: &AgentId, tokens: u64, scene: &Scene, cx: &App) -> AnyElement {
    let (l, p) = (cx.language(), cx.palette());
    let profile = scene.people.profile(agent);
    let name = profile.map_or(&agent.0, |profile| &profile.name).clone();
    let color = profile.map_or(p.soft, |profile| agent_bar(profile.tile.color, p.is_dark));
    let modes = profile.into_iter().flat_map(|it| [&it.chat, &it.terminal]);
    let reports = modes.flatten().any(|it| it.reports_usage);
    // Nothing used and nothing known are two different things.
    let amount = match tokens {
        0 if !reports => l.usage_is_not_reported().into(),
        _ => rounded(tokens),
    };
    let who = div()
        .h_flex()
        .gap(pt(8.))
        .children(profile.map(|profile| agent_tile(profile.tile, pt(13.))))
        .child(div().min_w_0().truncate().child(name.clone()));
    row(name.into(), who, tokens, amount, color, scene, cx)
}

fn by_duty(duty: &Duty, tokens: u64, scene: &Scene, cx: &App) -> AnyElement {
    let own = &scene.mission.terms.duties;
    let who = div().flex().child(duty_tag(duty, own, cx));
    let (name, color) = (cx.language().duty(duty, own), cx.palette().main.ground);
    row(name.into(), who, tokens, rounded(tokens), color, scene, cx)
}

/// A line of one height for both: who, a bar with their part of all, and how much that is.
fn row(
    name: SharedString,
    who: Div,
    tokens: u64,
    amount: String,
    color: Rgba,
    scene: &Scene,
    cx: &App,
) -> AnyElement {
    let p = cx.palette();
    let share = tokens as f32 / scene.mission.used().tokens().max(1) as f32;
    let words = format!("{name}, {amount}");
    div()
        .id(ElementId::Name(name))
        .role(Role::Label)
        .aria_label(words)
        .test_support()
        .h_flex()
        .h(pt(24.))
        .gap(pt(10.))
        .px(pt(8.))
        .second()
        .text_color(p.soft)
        .child(who.w(pt(110.)).flex_none())
        .child(meter(share, color, cx))
        .child(
            div()
                .flex_none()
                .min_w(pt(40.))
                .label()
                .text_right()
                .text_color(p.faint)
                .child(amount),
        )
        .into_any_element()
}
