use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{CallState, Presence, ScriptCall, Workflow};
use serde_json::Value;

use super::{MissionView, Scene, members::opens};
use crate::{
    ActiveLanguage as _, ActivePalette as _, KeyboardRing as _, Language, STRONG, Sign,
    Surfaces as _, TextSize as _, portrait, pt, sign, spoken,
};

impl MissionView {
    /// The phases of a script-led mission one below the other, each with a card for every agent
    /// call in it. Phases and calls that have not begun yet lie flat.
    pub(super) fn phases(&self, workflow: &Workflow, scene: &Scene, cx: &App) -> Div {
        let script = scene.mission.terms.script.as_deref().unwrap_or_default();
        let groups = phase_groups(workflow, script);
        if groups.is_empty() {
            return div().child(super::group_label(
                cx.language().nobody_has_joined(),
                None,
                cx,
            ));
        }
        div().v_flex().gap(pt(18.)).children(
            groups
                .into_iter()
                .enumerate()
                .map(|(nth, group)| self.phase_section(nth, group, workflow, scene, cx)),
        )
    }

    fn phase_section<'a>(
        &self,
        nth: usize,
        group: PhaseGroup<'a>,
        workflow: &'a Workflow,
        scene: &Scene,
        cx: &App,
    ) -> Div {
        let (l, p) = (cx.language(), cx.palette());
        let done = group.calls.iter().filter(|call| call.is_over()).count();
        let failed = group
            .calls
            .iter()
            .any(|call| matches!(call.state, CallState::Over(Err(_))));
        let is_last_begun = group.begun
            && group
                .name
                .is_some_and(|name| workflow.phases.last().is_some_and(|last| last == name));
        let phase_sign = if !group.begun {
            Sign::Planned
        } else if failed && workflow.error.is_some() {
            Sign::Failed
        } else if done == group.calls.len() && (!is_last_begun || workflow.output.is_some()) {
            Sign::Done
        } else {
            Sign::AtWork
        };
        let count = (!group.calls.is_empty()).then(|| l.parts_done(group.calls.len(), done));
        let title = group
            .name
            .map(str::to_owned)
            .unwrap_or_else(|| l.script().into());
        let head = div()
            .h_flex()
            .min_h(pt(26.))
            .gap(pt(8.))
            .px(pt(2.))
            .child(sign(phase_sign, pt(15.), cx))
            .child(
                spoken(title)
                    .text_size(pt(13.))
                    .font_weight(STRONG)
                    .text_color(p.ink),
            )
            .children(count.map(|words| spoken(words).second().text_color(p.faint)));

        let cards: Vec<_> = group
            .calls
            .into_iter()
            .enumerate()
            .map(|(call_nth, call)| self.call_card((nth, call_nth), call, scene, cx))
            .collect();
        let body = arrange_cards(cards, self.has_room);
        div()
            .v_flex()
            .gap(pt(7.))
            .child(head)
            .child(div().pl(pt(22.)).child(body))
    }

    fn call_card(
        &self,
        index: (usize, usize),
        call: &ScriptCall,
        scene: &Scene,
        cx: &App,
    ) -> AnyElement {
        let (l, p) = (cx.language(), cx.palette());
        let one = call.member.and_then(|id| scene.everybody.find(id));
        let now = scene.people.now;
        let (call_sign, result_line, is_begun) = match (&call.state, call.member) {
            (CallState::Over(Ok(value)), _) => (Sign::Done, summarize_value(value, l), true),
            (CallState::Over(Err(why)), _) => (Sign::Failed, first_line(why), true),
            (CallState::Unjoined(_), _) => {
                (Sign::Waiting, l.joining_to_the_branch().to_owned(), true)
            }
            (CallState::Open, Some(member)) => {
                let doing = self
                    .seen
                    .get(&member)
                    .and_then(|seen| seen.doing.as_ref())
                    .map(|it| it.to_string());
                let words = doing.unwrap_or_else(|| {
                    one.map_or_else(
                        || l.working().to_owned(),
                        |one| l.progress(one.session, now),
                    )
                });
                let state = one
                    .and_then(|one| Sign::of(Presence::of(&one.session.state, now)))
                    .unwrap_or(Sign::AtWork);
                (state, words, true)
            }
            (CallState::Open, None) => (Sign::Planned, l.waits_for_a_place().to_owned(), false),
        };
        let (name, asked) = (call.job.name.clone(), call.job.beginning().to_owned());
        let who = one.map(|one| l.session(one.session, scene.workbench));
        let parts = [
            name.clone(),
            Some(asked.clone()),
            who,
            Some(result_line.clone()),
        ];
        let spoken_label = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let ink = if is_begun { p.ink } else { p.soft };
        // Where it has a name, that says what it is about, and what is asked only adds to it.
        let asked = spoken(asked)
            .flex_1()
            .min_w_0()
            .truncate()
            .code()
            .text_color(if name.is_some() { p.faint } else { ink });
        let name = name.map(|name| {
            let name = spoken(name).min_w_0().truncate();
            name.list().font_weight(STRONG).text_color(ink)
        });

        let top = div()
            .h_flex()
            .w_full()
            .gap(pt(8.))
            .child(sign(call_sign, pt(13.), cx))
            .children(name)
            .child(asked)
            .children(one.map(|one| portrait(one.portrait, pt(15.))));
        let bottom = spoken(result_line)
            .w_full()
            .pl(pt(21.))
            .truncate()
            .label()
            .text_color(if is_begun { p.soft } else { p.faint });

        if let (true, Some(member)) = (is_begun, call.member) {
            return base::Button::new(("script-call", index.0 * 1000 + index.1))
                .accessibility_label(spoken_label)
                .on_click(opens(&self.desk, member, scene.mission))
                .keyboard_ring(cx)
                .v_flex()
                .w_full()
                .items_start()
                .justify_start()
                .gap(pt(4.))
                .px(pt(11.))
                .py(pt(9.))
                .card(cx)
                .hover(|card| card.bg(p.hover))
                .child(top)
                .child(bottom)
                .into_any_element();
        }
        div()
            .id(("script-call", index.0 * 1000 + index.1))
            .role(Role::Group)
            .aria_label(spoken_label)
            .test_support()
            .v_flex()
            .w_full()
            .gap(pt(4.))
            .px(pt(11.))
            .py(pt(9.))
            .map(|box_div| match is_begun {
                true => box_div.card(cx),
                false => box_div.well(cx),
            })
            .child(top)
            .child(bottom)
            .into_any_element()
    }
}

struct PhaseGroup<'a> {
    name: Option<&'a str>,
    calls: Vec<&'a ScriptCall>,
    begun: bool,
}

fn phase_groups<'a>(workflow: &'a Workflow, script: &'a str) -> Vec<PhaseGroup<'a>> {
    let mut groups = Vec::new();
    let unnamed: Vec<_> = workflow
        .calls
        .iter()
        .filter(|call| call.phase.is_none())
        .collect();
    if !unnamed.is_empty() {
        groups.push(PhaseGroup {
            name: None,
            calls: unnamed,
            begun: true,
        });
    }
    for phase in &workflow.phases {
        let calls = workflow
            .calls
            .iter()
            .filter(|call| call.phase.as_deref() == Some(phase.as_str()))
            .collect();
        groups.push(PhaseGroup {
            name: Some(phase.as_str()),
            calls,
            begun: true,
        });
    }
    for planned in declared_phases(script) {
        if !workflow.phases.iter().any(|begun| begun == planned)
            && !groups.iter().any(|group| group.name == Some(planned))
        {
            groups.push(PhaseGroup {
                name: Some(planned),
                calls: Vec::new(),
                begun: false,
            });
        }
    }
    groups
}

/// Finds literal `phase("...")` or `phase('...')` names in a Starlark script so phases still ahead
/// appear flat below those under way.
fn declared_phases(script: &str) -> Vec<&str> {
    let mut names = Vec::new();
    for line in script.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("phase(") else {
            continue;
        };
        let rest = rest.trim_start();
        let quote = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => q,
            _ => continue,
        };
        let rest = &rest[quote.len_utf8()..];
        if let Some((name, _)) = rest.split_once(quote)
            && !name.is_empty()
        {
            names.push(name);
        }
    }
    names
}

fn arrange_cards(cards: Vec<AnyElement>, two_columns: bool) -> Div {
    if !two_columns || cards.len() <= 1 {
        return div().v_flex().gap(pt(8.)).children(cards);
    }
    let mut rows = Vec::new();
    let mut iter = cards.into_iter();
    while let Some(first) = iter.next() {
        let row = match iter.next() {
            Some(second) => div()
                .flex()
                .gap(pt(8.))
                .child(div().flex_1().min_w_0().child(first))
                .child(div().flex_1().min_w_0().child(second)),
            None => div().flex().child(div().flex_1().min_w_0().child(first)),
        };
        rows.push(row);
    }
    div().v_flex().gap(pt(8.)).children(rows)
}

fn first_line(text: &str) -> String {
    text.trim()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// A result as words, as far as they can stand in one line.
fn summarize_value(value: &Value, l: Language) -> String {
    const MOST: usize = 300;
    let words: String = in_words(value).chars().take(MOST).collect();
    match words.is_empty() {
        true => l.done().to_owned(),
        false => words,
    }
}

fn in_words(value: &Value) -> String {
    let says_something = |words: &String| !words.is_empty();
    match value {
        Value::Null => String::new(),
        Value::String(text) => first_line(text),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        Value::Array(entries) => {
            let entries = entries.iter().map(in_words).filter(says_something);
            entries.collect::<Vec<_>>().join(", ")
        }
        Value::Object(fields) => {
            let fields = fields.iter().map(|(name, it)| (name, in_words(it)));
            let fields = fields.filter(|(_, words)| says_something(words));
            let fields = fields.map(|(name, words)| format!("{name}: {words}"));
            fields.collect::<Vec<_>>().join(", ")
        }
    }
}
