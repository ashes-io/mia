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

use gpui_kit::{component::StyledExt as _, prelude::*, *};
use mia_domain::{Formation, ItemId, MissionId, SessionId, Who, Workbench};

pub(crate) use self::items::draw_items;

use self::{board::BoardView, usage::By};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Closeup, Measures as _, TextSize as _,
    conversation::rounded,
    mission::{Everybody, Progress},
    pt, spoken,
    team::People,
    window::{
        desk::{Desk, Shown},
        entries,
    },
};

/// From this width on, in points, the members stand beside the items.
const ROOM_FOR_TWO: f32 = 640.;

/// How wide the column with the members is.
const MEMBERS: Rems = pt(320.);

pub struct MissionView {
    desk: Entity<Desk>,
    mission: MissionId,
    /// Those who take part, as far as they run.
    seen: HashMap<SessionId, Seen>,
    usage_by: By,
    /// The items at which the user reads what was said about them.
    open_gates: HashSet<ItemId>,
    board: Option<Entity<BoardView>>,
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
        let items = (progress.all > 0).then(|| {
            part()
                .flex_1()
                .min_w(pt(220.))
                .child(spoken(l.parts_done(progress.all, progress.done)).flex_none())
                .child(progress.bar(cx))
        });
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
                let right = div().flex_1().min_w_0().h_full().child(board);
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
            (false, Some(board)) => scrolls("members")
                .flex_1()
                .px(pt(8.))
                .child(members)
                .child(
                    div()
                        .v_flex()
                        .flex_none()
                        .child(group_label(cx.language().the_board(), None, cx))
                        .child(div().h(pt(420.)).overflow_hidden().child(board)),
                )
                .child(usage)
                .children(together)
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
