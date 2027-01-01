//! What stands in the side panel beside a mission: its items and gates, its brief with how each
//! requirement stands, or its script with the lines that run now, together with its team and limits.

use std::{
    collections::{BTreeSet, HashSet},
    ops::Range,
    rc::Rc,
};

use gpui_kit::{
    component::{
        Disableable as _, Sizable as _, StyledExt as _, WindowExt as _,
        clipboard::Clipboard,
        input::{InputEvent, InputState},
        popover::Popover,
    },
    prelude::*,
    *,
};
use mia_domain::{
    Duty, Formation, Gate, ItemId, Mission, MissionCommand, MissionId, MissionLimits,
    ScriptPosition, Space, Team, TeamRow, Who, Workbench, Workflow,
};
use uuid::Uuid;

use super::mission::{Scene, draw_items};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Measures as _, Sign, Surfaces as _,
    TextSize as _,
    bot::as_it_runs,
    button, main_button,
    mission::{Everybody, LineUp, MissionBounds},
    pt, radius, section_label,
    setup::permission_of_members,
    sign, small_button, small_heading, spoken,
    team::People,
    text_field,
    window::{
        desk::{Desk, Panel},
        pane::Content,
    },
};

pub fn open(desk: &Entity<Desk>, _: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| MissionPanel::new(desk, cx)).into()
}

pub(crate) struct MissionPanel {
    desk: Entity<Desk>,
    open_gates: HashSet<ItemId>,
    bounds: Option<(MissionId, MissionLimits, Entity<MissionBounds>)>,
}

impl MissionPanel {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        Self {
            desk: desk.clone(),
            open_gates: HashSet::new(),
            bounds: None,
        }
    }

    fn bounds_for(
        &mut self,
        mission: &Mission,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<MissionBounds> {
        if let Some((id, known, entity)) = &self.bounds
            && *id == mission.id
            && *known == mission.terms.limits
        {
            return entity.clone();
        }
        let (desk, id) = (self.desk.clone(), mission.id);
        let this = cx.weak_entity();
        let keep = move |limits: &MissionLimits, cx: &mut App| {
            this.update(cx, |panel, _| {
                if let Some((_, known, _)) = &mut panel.bounds {
                    known.clone_from(limits);
                }
            })
            .ok();
            desk.update(cx, |desk, cx| {
                desk.send(MissionCommand::SetLimits(id, limits.clone()), cx);
            });
        };
        let entity = MissionBounds::new(mission.terms.limits.clone(), keep, window, cx);
        self.bounds = Some((mission.id, mission.terms.limits.clone(), entity.clone()));
        entity
    }

    fn limits_control(
        &mut self,
        mission: &Mission,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = cx.language();
        let bounds = self.bounds_for(mission, window, cx);
        let summary = l.row(&l.mission_limits(&mission.terms.limits));
        let trigger = button("mission-limits", summary.clone())
            .icon(Icon::Limits.regular())
            .accessibility_label(l.limits_are(&summary));
        let popover = Popover::new("mission-limits")
            .trigger(trigger)
            .content(move |_, _, cx| {
                let width = cx.pixels(pt(340.));
                div().w(width).child(bounds.clone())
            });
        div()
            .v_flex()
            .gap(pt(6.))
            .child(small_heading(l.limits()))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(pt(6.))
                    .child(popover)
                    .child(self.permission(mission, cx)),
            )
    }

    /// What everybody in it may do without asking.
    fn permission(&self, mission: &Mission, cx: &App) -> AnyElement {
        let workbench = self.desk.read(cx).workbench();
        let (id, terms) = (mission.id, &mission.terms);
        let chosen = workbench.permission_of_members(terms, mission.space, mission.session);
        let desk = self.desk.clone();
        let set = move |permission, cx: &mut App| {
            let command = MissionCommand::SetPermission(id, permission);
            desk.update(cx, |desk, cx| desk.send(command, cx));
        };
        permission_of_members(chosen, set, cx)
    }

    fn team_section(
        &self,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let l = cx.language();
        let bot = as_it_runs(&self.desk, workbench.bot(mission.space.bot)?, cx);
        let team = mission.terms.team.as_ref();
        let named = team
            .into_iter()
            .flat_map(|team| &team.rows)
            .flat_map(|row| &row.entries)
            .map(|entry| entry.who.clone())
            .chain([Who::Bot(bot.id)])
            .collect::<Vec<_>>();
        let people = People::of(&self.desk, &named, cx).in_mission(mission, workbench);
        let people = Rc::new(people);
        let gates = workbench.parts_of(mission.id);
        let gates = gates.filter_map(|item| Some(&item.part.as_ref()?.gate));
        let judges: Vec<_> = gates.flat_map(Gate::duties).cloned().collect();
        let line_up = LineUp {
            bot: &bot,
            formation: mission.terms.formation,
            team,
            own: &mission.terms.duties,
            also_judge: &judges,
        };
        let (desk, id) = (self.desk.clone(), mission.id);
        let current_team = team.cloned();
        let set = move |row: TeamRow, _: &mut Window, cx: &mut App| {
            let mut updated = current_team.clone().unwrap_or_else(|| Team {
                id: Uuid::now_v7().into(),
                name: String::new(),
                rows: Vec::new(),
            });
            updated.set_row(row);
            desk.update(cx, |desk, cx| {
                desk.send(MissionCommand::SetTeam(id, updated), cx);
            });
        };
        let table = line_up.table(&self.desk, &people, set, cx);
        Some(
            div()
                .v_flex()
                .gap(pt(6.))
                .child(small_heading(l.team()))
                .child(table),
        )
    }

    fn brief_panel(&self, mission: &Mission, workbench: &Workbench, cx: &App) -> Div {
        let (l, p) = (cx.language(), cx.palette());
        let goal = workbench.item(mission.terms.goal);
        let goal_block = goal.map(|goal| {
            let done_means = goal.done_means.trim();
            div()
                .v_flex()
                .gap(pt(3.))
                .child(spoken(goal.title.clone()).list().text_color(p.ink))
                .children((!done_means.is_empty()).then(|| {
                    spoken(done_means.to_owned())
                        .second()
                        .line_height(relative(1.45))
                        .text_color(p.soft)
                }))
        });

        let report = workbench.mission_report(mission);
        let met = report
            .requirements
            .iter()
            .filter(|entry| entry.finding.is_some_and(|finding| finding.is_met))
            .count();
        let total = report.requirements.len();
        let count_text = format!("{met} / {total}");
        let req_head = div()
            .h_flex()
            .h(pt(26.))
            .justify_between()
            .second()
            .text_color(p.faint)
            .child(spoken(l.what_must_be_true()))
            .child(spoken(count_text));
        let req_rows = report.requirements.into_iter().map(|entry| {
            let mark = match entry.finding {
                Some(finding) if finding.is_met => Sign::Done,
                Some(_) => Sign::Failed,
                None => Sign::Planned,
            };
            let second = match entry.finding {
                Some(finding) => finding.how.trim().to_owned(),
                None => l.how_it_is_checked(entry.requirement.check.trim()),
            };
            div()
                .flex()
                .gap(pt(8.))
                .py(pt(4.))
                .child(div().flex_none().pt(pt(2.)).child(sign(mark, pt(13.), cx)))
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(pt(1.))
                        .child(
                            spoken(entry.requirement.text.trim().to_owned())
                                .detail()
                                .text_color(p.ink),
                        )
                        .child(spoken(second).label().text_color(p.faint)),
                )
        });
        let requirements = (total > 0).then(|| div().v_flex().child(req_head).children(req_rows));

        let off_limits = mission
            .terms
            .brief
            .as_ref()
            .map(|brief| &brief.off_limits[..])
            .unwrap_or_default();
        let forbidden = (!off_limits.is_empty()).then(|| {
            let rows = off_limits.iter().map(|what| {
                div()
                    .flex()
                    .gap(pt(8.))
                    .py(pt(3.))
                    .child(
                        div()
                            .flex_none()
                            .pt(pt(2.))
                            .text_color(p.faint)
                            .child(Icon::Close.regular().size(pt(12.))),
                    )
                    .child(spoken(what.clone()).detail().text_color(p.soft))
            });
            div()
                .v_flex()
                .gap(pt(2.))
                .child(
                    div()
                        .h_flex()
                        .h(pt(26.))
                        .second()
                        .text_color(p.faint)
                        .child(spoken(l.off_limits())),
                )
                .children(rows)
        });

        div()
            .v_flex()
            .gap(pt(12.))
            .children(goal_block)
            .children(requirements)
            .children(forbidden)
    }

    fn script_panel(
        &self,
        mission: &Mission,
        workbench: &Workbench,
        cx: &mut Context<Self>,
    ) -> Div {
        let (l, p) = (cx.language(), cx.palette());
        let script = mission.terms.script.as_deref().unwrap_or_default();
        let workflow = mission.workflow.as_ref();
        let active_lines = workflow
            .map(|workflow| running_lines(script, workflow))
            .unwrap_or_default();
        let error_line = workflow
            .and_then(|workflow| workflow.error.as_ref())
            .and_then(|error| error.position)
            .map(|pos| pos.line);
        let running_note = active_range_words(&active_lines, l).map(|words| {
            div()
                .h_flex()
                .gap(pt(6.))
                .label()
                .text_color(p.soft)
                .child(sign(Sign::AtWork, pt(12.), cx))
                .child(spoken(words))
        });

        let keep_button = {
            let desk = self.desk.clone();
            let space = mission.space;
            let script_text = script.to_owned();
            small_button("keep-mission-workflow", l.keep_as_workflow()).on_click(
                move |_, window, cx| {
                    open_keep_workflow_dialog(
                        desk.clone(),
                        space,
                        script_text.clone(),
                        Rc::new(|_| {}),
                        window,
                        cx,
                    );
                },
            )
        };
        let head = div()
            .h_flex()
            .justify_between()
            .gap(pt(8.))
            .child(small_heading(l.script()))
            .child(keep_button);

        let code = script_box(script, &active_lines, error_line, cx);
        let log = workflow
            .filter(|workflow| !workflow.log.is_empty())
            .map(|workflow| {
                let lines = workflow
                    .log
                    .iter()
                    .map(|entry| spoken(entry.text.clone()).code().text_color(p.soft));
                div()
                    .v_flex()
                    .gap(pt(4.))
                    .child(section_label(l.script_log(), workflow.log.len(), cx).mx(pt(-8.)))
                    .child(
                        div()
                            .v_flex()
                            .gap(pt(2.))
                            .px(pt(10.))
                            .py(pt(8.))
                            .well(cx)
                            .children(lines),
                    )
            });
        let output = workflow
            .and_then(|workflow| workflow.output.as_deref())
            .map(str::trim_end)
            .filter(|text| !text.is_empty())
            .map(|text| {
                let copy = Clipboard::new("copy-script-output")
                    .value(text.to_owned())
                    .small()
                    .tooltip(l.copy())
                    .accessibility_label(l.copy());
                div()
                    .v_flex()
                    .gap(pt(4.))
                    .child(
                        div()
                            .h_flex()
                            .justify_between()
                            .gap(pt(8.))
                            .child(small_heading(l.script_output()))
                            .child(copy),
                    )
                    .child(
                        div()
                            .px(pt(10.))
                            .py(pt(8.))
                            .well(cx)
                            .child(spoken(text.to_owned()).code().text_color(p.ink)),
                    )
            });

        div()
            .v_flex()
            .gap(pt(12.))
            .child(head)
            .children(running_note)
            .child(code)
            .children(self.team_section(mission, workbench, cx))
            .children(log)
            .children(output)
    }

    fn items_panel(&self, mission: &Mission, workbench: &Workbench, cx: &mut Context<Self>) -> Div {
        let everybody = Everybody::of(mission, workbench);
        let runs: Vec<_> = everybody
            .all()
            .map(|one| Who::Agent(one.session.agent.clone()))
            .collect();
        let scene = Scene {
            workbench,
            mission,
            people: People::of(&self.desk, &runs, cx),
            everybody,
        };
        let this = cx.weak_entity();
        let toggle = move |id: ItemId, _: &mut Window, cx: &mut App| {
            this.update(cx, |panel, cx| {
                if !panel.open_gates.remove(&id) {
                    panel.open_gates.insert(id);
                }
                cx.notify();
            })
            .ok();
        };
        draw_items(&self.desk, &scene, false, &self.open_gates, toggle, cx)
    }
}

impl Render for MissionPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.desk.read(cx);
        let panel = state.side();
        let Some(Content::Mission { mission: id }) = state.shown() else {
            return div().into_any_element();
        };
        let workbench = state.workbench().clone();
        let Some(mission) = workbench.mission(id) else {
            return div().into_any_element();
        };
        let main = match (panel, mission.terms.formation) {
            (Some(Panel::Brief), _) | (_, Formation::Teamwork) if mission.terms.brief.is_some() => {
                self.brief_panel(mission, &workbench, cx)
            }
            (Some(Panel::Script), _) | (_, Formation::Workflow)
                if mission.terms.script.is_some() =>
            {
                self.script_panel(mission, &workbench, cx)
            }
            _ => self.items_panel(mission, &workbench, cx),
        };
        let show_team = !matches!(panel, Some(Panel::Script))
            && (mission.terms.formation != Formation::Workflow || mission.terms.script.is_none())
            && mission.terms.formation.arrangement().lead != mia_domain::Leads::Script;
        let team = show_team
            .then(|| self.team_section(mission, &workbench, cx))
            .flatten();
        let limits = self.limits_control(mission, window, cx);
        div()
            .id("mission-panel")
            .v_flex()
            .size_full()
            .overflow_y_scroll()
            .px(pt(12.))
            .pb(pt(16.))
            .gap(pt(14.))
            .child(main)
            .children(team)
            .child(limits)
            .into_any_element()
    }
}

/// Which 1-based lines of `script` are running right now, spanning multi-line `agent(...)` calls.
fn running_lines(script: &str, workflow: &Workflow) -> BTreeSet<usize> {
    let lines: Vec<&str> = script.lines().collect();
    let mut active = BTreeSet::new();
    for call in &workflow.calls {
        if call.is_over() || call.member.is_none() {
            continue;
        }
        let Some(ScriptPosition { line, column }) = call.position else {
            continue;
        };
        if line == 0 || line > lines.len() {
            continue;
        }
        let mut depth = 0_i32;
        let mut opened = false;
        for current in line..=lines.len() {
            active.insert(current);
            let text = lines[current - 1];
            let slice = if current == line {
                let start = text
                    .char_indices()
                    .nth(column.saturating_sub(1))
                    .map_or(0, |(idx, _)| idx);
                &text[start..]
            } else {
                text
            };
            let mut in_quote: Option<char> = None;
            let mut escaped = false;
            for ch in slice.chars() {
                if let Some(q) = in_quote {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == q {
                        in_quote = None;
                    }
                    continue;
                }
                match ch {
                    '"' | '\'' => in_quote = Some(ch),
                    '#' => break,
                    '(' => {
                        depth += 1;
                        opened = true;
                    }
                    ')' if opened => {
                        depth -= 1;
                        if depth <= 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if !opened || depth <= 0 {
                break;
            }
        }
    }
    active
}

fn active_range_words(active: &BTreeSet<usize>, l: Language) -> Option<String> {
    let first = *active.first()?;
    let last = *active.last()?;
    Some(match first == last {
        true => l.running_line(first),
        false => l.running_lines(first, last),
    })
}

fn script_box(
    script: &str,
    active: &BTreeSet<usize>,
    error_line: Option<usize>,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.palette();
    let rows = script.lines().enumerate().map(|(idx, line)| {
        let number = idx + 1;
        let is_error = error_line == Some(number);
        let is_active = active.contains(&number);
        let styled = highlight_starlark(line, cx);
        div()
            .h_flex()
            .min_h(pt(19.))
            .px(pt(8.))
            .gap(pt(10.))
            .rounded(pt(4.))
            .when(is_active && !is_error, |row| row.bg(p.place))
            .when(is_error, |row| row.bg(p.removed_line))
            .child(
                div()
                    .w(pt(20.))
                    .flex_none()
                    .text_right()
                    .code()
                    .text_color(if is_error {
                        p.red.text
                    } else if is_active {
                        p.ink
                    } else {
                        p.faint
                    })
                    .child(number.to_string()),
            )
            .child(
                div()
                    .code()
                    .whitespace_nowrap()
                    .text_color(p.ink)
                    .child(styled),
            )
    });
    div()
        .id("workflow-script")
        .max_h(pt(340.))
        .overflow_scroll()
        .py(pt(8.))
        .px(pt(4.))
        .rounded(radius::CONTROL)
        .bg(p.well)
        .child(div().v_flex().min_w_full().children(rows))
}

pub(crate) fn open_keep_workflow_dialog(
    desk: Entity<Desk>,
    space: Space,
    script: String,
    on_saved: Rc<dyn Fn(&mut App)>,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|cx| KeepWorkflowForm::new(desk, space, script, on_saved, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .w(cx.pixels(pt(360.)))
            .title(cx.language().keep_as_workflow())
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}

struct KeepWorkflowForm {
    desk: Entity<Desk>,
    space: Space,
    script: String,
    name: Entity<InputState>,
    saving: bool,
    on_saved: Rc<dyn Fn(&mut App)>,
}

impl KeepWorkflowForm {
    fn new(
        desk: Entity<Desk>,
        space: Space,
        script: String,
        on_saved: Rc<dyn Fn(&mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&name, window, |form, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => form.save(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })
        .detach();
        name.update(cx, |name, cx| name.focus(window, cx));
        Self {
            desk,
            space,
            script,
            name,
            saving: false,
            on_saved,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return self.name.update(cx, |input, cx| input.focus(window, cx));
        }
        self.saving = true;
        let host = self.desk.read(cx).host().clone();
        let saved = host.keep_workflow(self.space, name, self.script.clone(), cx);
        let desk = self.desk.clone();
        let on_saved = self.on_saved.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = saved.await;
            cx.update(|window, cx| {
                this.update(cx, |form, _| form.saving = false).ok();
                match result {
                    Ok(()) => {
                        on_saved(cx);
                        window.close_dialog(cx);
                    }
                    Err(refused) => {
                        desk.update(cx, |desk, cx| desk.refuse(refused, cx));
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for KeepWorkflowForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.language();
        let is_empty = self.name.read(cx).value().trim().is_empty() || self.saving;
        let field = text_field(&self.name, l.workflow_name(), cx);
        let save = main_button("save-workflow", l.save_workflow())
            .disabled(is_empty)
            .on_click(cx.listener(|form, _, window, cx| form.save(window, cx)));
        div()
            .v_flex()
            .gap(pt(10.))
            .child(field)
            .child(div().h_flex().justify_end().child(save))
    }
}

fn highlight_starlark(line: &str, cx: &App) -> StyledText {
    const KEYWORDS: &[&str] = &[
        "and", "break", "continue", "def", "elif", "else", "False", "for", "if", "in", "lambda",
        "None", "not", "or", "pass", "return", "True",
    ];

    let p = cx.palette();
    let style = |color: Rgba| HighlightStyle {
        color: Some(color.into()),
        ..HighlightStyle::default()
    };
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'#' {
            highlights.push((i..bytes.len(), style(p.faint)));
            break;
        }
        if b == b'"' || b == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                if bytes[i] == b {
                    i += 1;
                    break;
                }
                i += 1;
            }
            highlights.push((start..i, style(p.green.text)));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            if KEYWORDS.contains(&word) {
                highlights.push((start..i, style(p.violet.text)));
            } else if bytes.get(i) == Some(&b'(') {
                highlights.push((start..i, style(p.blue.text)));
            }
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            highlights.push((start..i, style(p.teal.text)));
            continue;
        }
        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }
    let _ = Duty::Build;
    StyledText::new(SharedString::from(line.to_owned())).with_highlights(highlights)
}
