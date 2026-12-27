//! A team at work on one goal: who is at what, what is done, what it has used, and how they work
//! together.

mod board;
pub(crate) mod gate;
mod items;
mod members;
mod milestones;
mod phases;
mod together;
mod usage;

use std::collections::{HashMap, HashSet};

use gpui_kit::{base, component::StyledExt as _, prelude::*, *};
use mia_domain::{Formation, ItemId, ItemState, MissionId, SessionId, Who, Workbench};

pub(crate) use self::items::draw_items;

use self::{board::BoardView, members::opens, usage::By};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Icon, KeyboardRing as _, Measures as _,
    STRONG, Sign, TextSize as _, choice,
    conversation::rounded,
    mission::{Everybody, MissionStands, Progress},
    portrait, pt, radius, sign, spoken,
    team::People,
    window::{
        desk::{Desk, Shown},
        entries,
        words::joined,
    },
};

/// From this width on, in points, the members stand beside the items or board.
const ROOM_FOR_TWO: f32 = 580.;

/// How wide the column with the members is.
const MEMBERS: Rems = pt(276.);

/// Maximum active task pills shown above the Swarm board before summarizing with `+N`.
const ACTIVE_TASK_PILLS: usize = 4;

/// Maximum member portraits shown in the compact narrow team bar.
const COMPACT_FACES: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SwarmTab {
    #[default]
    Board,
    Tasks,
}

pub struct MissionView {
    desk: Entity<Desk>,
    mission: MissionId,
    /// Those who take part, as far as they run.
    seen: HashMap<SessionId, Seen>,
    usage_by: By,
    /// The items at which the user reads what was said about them.
    open_gates: HashSet<ItemId>,
    board: Option<Entity<BoardView>>,
    swarm_tab: SwarmTab,
    team_open: bool,
    has_room: bool,
    auto_opened_halt: bool,
}

/// Somebody at work.
struct Seen {
    /// What they are at, as far as their agent says it.
    doing: Option<SharedString>,
    _changes: Subscription,
}

/// What the parts of the view are drawn from.
pub(crate) struct Scene<'a> {
    pub workbench: &'a Workbench,
    pub mission: &'a mia_domain::Mission,
    pub everybody: Everybody<'a>,
    pub people: People,
}

impl MissionView {
    pub fn new(mission: MissionId, desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<crate::Language>(|view, cx| {
            view.seen.clear();
            cx.notify();
        })
        .detach();
        let agents = desk.read(cx).agents().clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        let id = cx.entity_id();
        cx.on_release(move |view, cx| {
            view.desk
                .update(cx, |desk, cx| desk.oversee(id, Default::default(), cx));
        })
        .detach();
        Self {
            desk: desk.clone(),
            mission,
            seen: HashMap::new(),
            usage_by: By::Agent,
            open_gates: HashSet::new(),
            board: None,
            swarm_tab: SwarmTab::Board,
            team_open: false,
            has_room: true,
            auto_opened_halt: false,
        }
    }

    /// Looks closely at everybody who runs, to know what they are at.
    fn watch(&mut self, everybody: &Everybody, cx: &mut Context<Self>) {
        let running = everybody.running().map(|one| one.session.id);
        let running: Vec<_> = running.collect();
        self.seen.retain(|session, _| running.contains(session));
        for session in &running {
            if self.seen.contains_key(session) {
                continue;
            }
            let session = *session;
            let closeup = self.desk.update(cx, |desk, cx| desk.closeup(session, cx));
            let doing = doing_now(&closeup, cx);
            // An agent has news a hundred times a second, and seldom does something else.
            let changes = cx.observe(&closeup, move |view, closeup, cx| {
                let doing = doing_now(&closeup, cx);
                if let Some(seen) = view.seen.get_mut(&session)
                    && seen.doing != doing
                {
                    seen.doing = doing;
                    cx.notify();
                }
            });
            let seen = Seen {
                doing,
                _changes: changes,
            };
            self.seen.insert(session, seen);
        }
        let view = cx.entity_id();
        let running = running.into_iter().collect();
        (self.desk).update(cx, |desk, cx| desk.oversee(view, running, cx));
    }

    /// How far it is, what it has used of its limits, for how long it goes on, and how many may
    /// work at the same time.
    fn progress(&self, scene: &Scene, cx: &App) -> Div {
        let (l, p) = (cx.language(), cx.palette());
        let (mission, used) = (scene.mission, scene.mission.used());
        let limits = &mission.terms.limits;
        let progress = Progress::of(mission, scene.workbench);
        let part = || div().h_flex().gap(pt(8.));
        let items = if progress.all > 0 {
            Some(
                part()
                    .flex_1()
                    .min_w(pt(220.))
                    .child(spoken(l.parts_done(progress.all, progress.done)).flex_none())
                    .child(progress.bar(cx)),
            )
        } else if mission.is_at_work() {
            Some(
                part()
                    .child(sign(Sign::AtWork, pt(13.), cx))
                    .child(spoken(l.dividing_the_work())),
            )
        } else {
            None
        };
        let tokens = match limits.tokens {
            Some(limit) => {
                let share = used.tokens() as f32 / limit.max(1) as f32;
                let words = l.tokens_of_the_limit(&rounded(limit), &rounded(used.tokens()));
                part()
                    .flex_1()
                    .min_w(pt(180.))
                    .child(spoken(words).flex_none())
                    .child(meter(share, p.main.ground, cx))
            }
            None => part().child(spoken(l.tokens(used.tokens()))),
        };
        let time = spoken(l.time_of_mission(mission, scene.people.now));
        let at_once = limits
            .members
            .map(|members| spoken(l.so_many_at_once(members)));
        div()
            .h_flex()
            .flex_none()
            .flex_wrap()
            .gap_x(pt(22.))
            .gap_y(pt(6.))
            .px(pt(16.))
            .pb(pt(12.))
            .second()
            .text_color(p.soft)
            .children(items)
            .child(tokens)
            .child(
                part()
                    .flex_none()
                    .gap(pt(22.))
                    .child(time)
                    .children(at_once),
            )
    }

    fn swarm_workspace(
        &self,
        board: Entity<BoardView>,
        scene: &Scene,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = cx.language();
        let progress = Progress::of(scene.mission, scene.workbench);
        let tasks_label: SharedString = match progress.all > 0 {
            true => l.swarm_tasks_progress(progress.all, progress.done).into(),
            false => l.swarm_tasks().into(),
        };
        let view = cx.weak_entity();
        let tabs = choice(
            "swarm-workspace",
            [SharedString::from(l.the_board()), tasks_label],
            usize::from(self.swarm_tab == SwarmTab::Tasks),
            move |nth, _, cx| {
                let picked = match nth {
                    1 => SwarmTab::Tasks,
                    _ => SwarmTab::Board,
                };
                view.update(cx, |view, cx| {
                    if view.swarm_tab != picked {
                        view.swarm_tab = picked;
                        cx.notify();
                    }
                })
                .ok();
            },
            cx,
        );
        let filter = (self.swarm_tab == SwarmTab::Board)
            .then(|| board.update(cx, |board, cx| board.filter_choice(cx)))
            .flatten();
        let bar = div()
            .flex_none()
            .h_flex()
            .flex_wrap()
            .justify_between()
            .gap(pt(8.))
            .px(pt(12.))
            .pb(pt(6.))
            .child(tabs)
            .children(filter);

        let active_strip = (self.swarm_tab == SwarmTab::Board)
            .then(|| self.active_tasks_strip(scene, cx))
            .flatten();
        let body = match self.swarm_tab {
            SwarmTab::Board => div().flex_1().min_h_0().child(board).into_any_element(),
            SwarmTab::Tasks => div()
                .id("swarm-tasks")
                .v_flex()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(pt(12.))
                .pb(pt(16.))
                .child(self.items(scene, cx))
                .into_any_element(),
        };
        div()
            .v_flex()
            .size_full()
            .min_h_0()
            .child(bar)
            .children(active_strip)
            .child(body)
    }

    fn active_tasks_strip(&self, scene: &Scene, cx: &Context<Self>) -> Option<AnyElement> {
        let (l, p) = (cx.language(), cx.palette());
        let active: Vec<_> = scene
            .workbench
            .parts_of(scene.mission.id)
            .filter(|item| {
                matches!(
                    item.state(),
                    ItemState::InProgress | ItemState::Waiting { .. } | ItemState::NeedsYou(_)
                )
            })
            .collect();
        if active.is_empty() {
            return None;
        }
        let pills = active
            .iter()
            .take(ACTIVE_TASK_PILLS)
            .enumerate()
            .map(|(nth, item)| {
                let label = format!("#{} {}", item.number, item.title);
                let desk = self.desk.clone();
                let id = item.id;
                let worker = scene
                    .works_on(item)
                    .map(|one| opens(&desk, one.session.id, scene.mission));
                base::Button::new(("active-task", nth))
                    .accessibility_label(label.clone())
                    .on_click(
                        move |event: &ClickEvent, window: &mut Window, cx: &mut App| match &worker {
                            Some(open) => open(event, window, cx),
                            None => desk.update(cx, |desk, cx| desk.open_item_beside(id, cx)),
                        },
                    )
                    .keyboard_ring(cx)
                    .h_flex()
                    .h(pt(24.))
                    .max_w(pt(210.))
                    .gap(pt(5.))
                    .px(pt(8.))
                    .rounded(radius::CONTROL)
                    .bg(p.quiet)
                    .hover(|it| it.bg(p.hover))
                    .detail()
                    .text_color(p.ink)
                    .child(sign(item.state(), pt(11.), cx))
                    .child(div().min_w_0().truncate().child(label))
            });
        let extra = active.len().saturating_sub(ACTIVE_TASK_PILLS);
        let more = (extra > 0).then(|| {
            let text = l.and_more_members(extra);
            base::Button::new("more-active-tasks")
                .accessibility_label(text.clone())
                .on_click(cx.listener(|view, _, _, cx| {
                    view.swarm_tab = SwarmTab::Tasks;
                    cx.notify();
                }))
                .keyboard_ring(cx)
                .h_flex()
                .h(pt(24.))
                .px(pt(7.))
                .rounded(radius::CONTROL)
                .bg(p.quiet)
                .hover(|it| it.bg(p.hover))
                .label()
                .text_color(p.soft)
                .child(text)
        });
        Some(
            div()
                .id("active-tasks")
                .test_support()
                .flex_none()
                .h_flex()
                .flex_wrap()
                .gap(pt(6.))
                .px(pt(12.))
                .pb(pt(6.))
                .children(pills)
                .children(more)
                .into_any_element(),
        )
    }

    fn narrow_team_bar(
        &self,
        members: Div,
        usage: Div,
        scene: &Scene,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (l, p) = (cx.language(), cx.palette());
        let stands = MissionStands::of(scene.mission, scene.workbench, l);
        let present: Vec<_> = scene
            .everybody
            .lead
            .iter()
            .chain(&scene.everybody.at_work)
            .chain(&scene.everybody.on_standby)
            .collect();
        let faces: Vec<AnyElement> = present
            .iter()
            .take(COMPACT_FACES)
            .enumerate()
            .map(|(nth, one)| {
                if self.team_open {
                    portrait(one.portrait, pt(20.)).into_any_element()
                } else {
                    let label = self.member_spoken(one, scene, cx);
                    let chip = base::Button::new(("compact-member", nth))
                        .accessibility_label(label)
                        .on_click(opens(&self.desk, one.session.id, scene.mission))
                        .keyboard_ring(cx)
                        .rounded_full()
                        .child(portrait(one.portrait, pt(20.)));
                    self.with_member_menu(chip, one, scene, cx)
                }
            })
            .collect();
        let extra = present.len().saturating_sub(COMPACT_FACES);
        let more_faces = (extra > 0).then(|| {
            spoken(l.and_more_members(extra))
                .label()
                .text_color(p.faint)
        });
        let toggle_label = joined([l.team(), &stands.words]);
        let chevron = match self.team_open {
            true => Icon::Up.regular(),
            false => Icon::Down.regular(),
        };
        let toggle = base::Button::new("toggle-team")
            .accessibility_label(toggle_label)
            .aria_expanded(self.team_open)
            .on_click(cx.listener(|view, _, _, cx| {
                view.team_open = !view.team_open;
                cx.notify();
            }))
            .keyboard_ring(cx)
            .h_flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .h(pt(28.))
            .gap(pt(6.))
            .px(pt(8.))
            .rounded(radius::CONTROL)
            .hover(|it| it.bg(p.hover))
            .detail()
            .font_weight(STRONG)
            .text_color(p.soft)
            .child(sign(stands.sign, pt(12.), cx))
            .child(div().min_w_0().truncate().child(stands.words))
            .child(chevron.size(pt(13.)).text_color(p.faint));
        let bar = div()
            .flex_none()
            .h_flex()
            .gap(pt(6.))
            .px(pt(12.))
            .pb(pt(4.))
            .children(faces)
            .children(more_faces)
            .child(toggle);
        let drawer = self.team_open.then(|| {
            div()
                .id("team-drawer")
                .test_support()
                .v_flex()
                .flex_none()
                .max_h(pt(220.))
                .overflow_y_scroll()
                .px(pt(8.))
                .pb(pt(8.))
                .gap(pt(10.))
                .border_b_1()
                .border_color(p.line)
                .child(members)
                .child(usage)
        });
        div()
            .id("team-bar")
            .v_flex()
            .flex_none()
            .child(bar)
            .children(drawer)
    }

    /// Finds out how much room there is, which is known only once it has been drawn.
    fn mind_the_room(
        &self,
        cx: &Context<Self>,
    ) -> impl Fn(Vec<Bounds<Pixels>>, &mut Window, &mut App) + 'static + use<> {
        let (view, known) = (cx.weak_entity(), self.has_room);
        move |parts, window, cx| {
            let Some(part) = parts.first() else { return };
            let has_room = cx.points(part.size.width) >= ROOM_FOR_TWO;
            if has_room != known {
                let view = view.clone();
                window.defer(cx, move |_, cx| {
                    let learn = |view: &mut Self, cx: &mut Context<Self>| {
                        view.has_room = has_room;
                        cx.notify();
                    };
                    view.update(cx, learn).ok();
                });
            }
        }
    }
}

/// What an agent is doing right now, if it says so.
fn doing_now(closeup: &Entity<Closeup>, cx: &App) -> Option<SharedString> {
    let activity = closeup.read(cx).live().activity()?;
    Some(cx.language().activity(&activity))
}

/// How much of something is used, as thin as a line.
fn meter(share: f32, color: Rgba, cx: &App) -> Div {
    let thick = pt(4.);
    let used = div().h_full().rounded(pt(2.)).bg(color);
    div()
        .flex_1()
        .min_w(pt(44.))
        .h(thick)
        .rounded(pt(2.))
        .bg(cx.palette().track)
        .child(used.w(relative(share.clamp(0., 1.))))
}

/// The name of a group, and what else there is to say about it.
fn group_label(name: impl Into<SharedString>, more: Option<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .h_flex()
        .h(pt(26.))
        .gap(pt(6.))
        .px(pt(8.))
        .second()
        .text_color(p.faint)
        .child(spoken(name))
        .children(more.map(spoken))
}

impl Render for MissionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let workbench = self.desk.read(cx).workbench().clone();
        let Some(mission) = workbench.mission(self.mission) else {
            return div().into_any_element();
        };
        let everybody = Everybody::of(mission, &workbench);
        self.watch(&everybody, cx);
        let runs = everybody
            .all()
            .map(|one| Who::Agent(one.session.agent.clone()))
            .chain(
                mission
                    .members
                    .iter()
                    .flat_map(|member| &member.appointment.instead_of)
                    .map(|(who, _)| who.clone()),
            )
            .chain(
                mission
                    .terms
                    .team
                    .iter()
                    .flat_map(|team| &team.rows)
                    .flat_map(|row| &row.entries)
                    .map(|entry| entry.who.clone()),
            );
        let runs: Vec<_> = runs.collect();
        let scene = Scene {
            workbench: &workbench,
            mission,
            people: People::of(&self.desk, &runs, cx),
            everybody,
        };
        let is_halted = mission.standstill().is_some()
            || matches!(mission.state(), mia_domain::MissionState::Stopped(_));
        if is_halted {
            if !self.auto_opened_halt {
                self.auto_opened_halt = true;
                let should_open = {
                    let state = self.desk.read(cx);
                    state.shown()
                        == Some(crate::window::pane::Content::Mission {
                            mission: self.mission,
                        })
                        && state.side().is_none()
                        && !state.is_side_covering()
                };
                if should_open {
                    let panel = match mission.terms.formation {
                        Formation::Teamwork => crate::window::desk::Panel::Brief,
                        Formation::Workflow => crate::window::desk::Panel::Script,
                        _ => crate::window::desk::Panel::Items,
                    };
                    let desk = self.desk.clone();
                    window.defer(cx, move |_, cx| {
                        desk.update(cx, |desk, cx| desk.open_side(panel, cx));
                    });
                }
            }
        } else {
            self.auto_opened_halt = false;
        }
        let halt = entries::mission(&self.desk, self.mission, Shown::InPlace, cx);
        let halt = halt.map(|card| div().flex_none().px(pt(16.)).pb(pt(12.)).child(card));
        let members = self.members(&scene, cx);
        let is_swarm = mission.terms.formation == Formation::Swarm;
        let board = is_swarm.then(|| {
            self.board
                .get_or_insert_with(|| {
                    cx.new(|cx| BoardView::new(self.mission, &self.desk, window, cx))
                })
                .clone()
        });
        let work = (!is_swarm).then(|| match mission.terms.formation {
            Formation::Teamwork if workbench.course(mission).is_some() => {
                self.milestones(&scene, cx)
            }
            Formation::Workflow
                if mission
                    .workflow
                    .as_ref()
                    .is_some_and(|it| !it.phases.is_empty() || !it.calls.is_empty()) =>
            {
                let workflow = mission.workflow.as_ref().expect("checked above");
                self.phases(workflow, &scene, cx)
            }
            _ => self.items(&scene, cx),
        });
        let usage = self.usage(&scene, cx);
        let together = together::picture(&scene, cx);
        let scrolls = |id: &'static str| {
            div()
                .id(id)
                .v_flex()
                .min_h_0()
                .overflow_y_scroll()
                .pb(pt(16.))
                .gap(pt(12.))
        };
        let below = match (self.has_room, board) {
            (true, Some(board)) => {
                let left = scrolls("members").flex_none().w(MEMBERS).pl(pt(8.));
                let right = div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.swarm_workspace(board, &scene, cx));
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(left.child(members).child(usage).children(together))
                    .child(right)
                    .into_any_element()
            }
            (true, None) => {
                let left = scrolls("members").flex_none().w(MEMBERS).pl(pt(8.));
                let right = scrolls("items").flex_1().min_w_0().px(pt(16.));
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(left.child(members).child(usage).children(together))
                    .child(right.children(work))
                    .into_any_element()
            }
            (false, Some(board)) => div()
                .v_flex()
                .flex_1()
                .min_h_0()
                .child(self.narrow_team_bar(members, usage, &scene, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.swarm_workspace(board, &scene, cx)),
                )
                .into_any_element(),
            (false, None) => scrolls("members")
                .flex_1()
                .px(pt(8.))
                .child(members)
                .children(work)
                .child(usage)
                .children(together)
                .into_any_element(),
        };
        div()
            .size_full()
            .on_children_prepainted(self.mind_the_room(cx))
            .child(
                div()
                    .v_flex()
                    .size_full()
                    .child(self.progress(&scene, cx))
                    .children(halt)
                    .child(below),
            )
            .into_any_element()
    }
}
