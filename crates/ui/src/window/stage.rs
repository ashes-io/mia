//! The content area: the panes as the user has arranged them, and what happens while they arrange
//! them anew.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gpui_kit::{
    Along as _,
    component::{StyledExt as _, WindowExt as _, input::InputState},
    prelude::*,
    *,
};
use mia_domain::{MissionId, Mode, PageId, ProjectId, SessionId};

use super::{
    desk::{Desk, Page},
    divider::GAP,
    frame::moves_window,
    keys::Shortcut,
    pane::{self, Content, Ghost, Held, Seat, Seen},
    panes::{Border, Layout, PaneId, Panes, Room, Target},
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Measures as _, Surfaces as _, TextSize as _,
    button, empty_state, main_button, pt, radius, spoken,
    views::{self, MissionView, PageView, RoomView, SessionView},
};

/// What a pane needs at least.
const LEAST: Size<Rems> = Size {
    width: pt(280.),
    height: pt(180.),
};

/// How long a pane takes to get to another place.
const MOVE: Duration = Duration::from_millis(180);

/// How thick the ring around the active pane is.
const RING: Rems = pt(1.5);

pub struct Stage {
    desk: Entity<Desk>,
    /// Kept while a session has a pane, so that it is found as it was left.
    sessions: HashMap<SessionId, Entity<SessionView>>,
    pages: HashMap<(SessionId, PageId), Entity<PageView>>,
    missions: HashMap<MissionId, Entity<MissionView>>,
    rooms: HashMap<ProjectId, Entity<RoomView>>,
    filters: HashMap<PaneId, Entity<InputState>>,
    panes: HashMap<PaneId, Frame>,
    /// The active pane with what it shows.
    active: (PaneId, Option<(Content, Option<Mode>)>),
    /// That has changed, and the keyboard has yet to follow the user there.
    has_moved: bool,
    /// The pane is the same and shows something else, so that what had the keyboard there is gone.
    shows_other: bool,
    /// What the user drags, and where it goes if it is dropped now.
    dragged: Option<(Held, Option<Target>)>,
    /// The user drags a border.
    resizes: bool,
    pointed: Option<PaneId>,
    /// The place all panes had when they were drawn last.
    area: Bounds<Pixels>,
}

/// One pane on the screen.
struct Frame {
    focus: FocusHandle,
    /// Of what is below the header.
    content: FocusHandle,
    /// Whoever takes the keyboard into the pane works there from now on.
    _entered: Subscription,
    place: Bounds<Pixels>,
    /// Where it came from and since when, while it is on its way.
    way: Option<(Bounds<Pixels>, Instant)>,
}

impl Frame {
    /// Where the pane is now, and whether it is still on its way.
    fn bounds(&mut self, now: Instant) -> (Bounds<Pixels>, bool) {
        let Some((from, since)) = self.way else {
            return (self.place, false);
        };
        let passed = now.duration_since(since).as_secs_f32() / MOVE.as_secs_f32();
        if passed >= 1. {
            self.way = None;
            return (self.place, false);
        }
        let done = 1. - (1. - passed).powi(3);
        let between = |from: Pixels, to: Pixels| from + (to - from) * done;
        let to = self.place;
        let bounds = Bounds::from_corners(
            point(
                between(from.left(), to.left()),
                between(from.top(), to.top()),
            ),
            point(
                between(from.right(), to.right()),
                between(from.bottom(), to.bottom()),
            ),
        );
        (bounds, true)
    }

    fn go_to(&mut self, place: Bounds<Pixels>, slides: bool, now: Instant) {
        if place != self.place {
            let from = self.bounds(now).0;
            self.way = slides.then_some((from, now));
            self.place = place;
        }
    }
}

/// The border the user is dragging, as it was when they took hold of it.
struct Grabbed(Border);

/// Something to be drawn at a place of its own.
type Placed = (AnyElement, Bounds<Pixels>);

impl Stage {
    pub fn new(desk: &Entity<Desk>, cx: &mut Context<Self>) -> Self {
        cx.observe(desk, |stage, _, cx| {
            stage.follow(cx);
            cx.notify();
        })
        .detach();
        let mut stage = Self {
            desk: desk.clone(),
            sessions: HashMap::new(),
            pages: HashMap::new(),
            missions: HashMap::new(),
            rooms: HashMap::new(),
            filters: HashMap::new(),
            panes: HashMap::new(),
            active: (desk.read(cx).panes().active(), None),
            has_moved: false,
            shows_other: false,
            dragged: None,
            resizes: false,
            pointed: None,
            area: Bounds::default(),
        };
        stage.follow(cx);
        stage
    }

    /// Lets go of what is closed, and notes where the user is now.
    fn follow(&mut self, cx: &App) {
        let desk = self.desk.read(cx);
        let panes = desk.panes();
        let all = panes.all();
        let has_pane = |content| panes.pane_of(&content).is_some();
        self.sessions
            .retain(|session, _| has_pane(Content::Session(*session)));
        self.pages
            .retain(|(session, page), _| has_pane(Content::Page(*session, *page)));
        (self.missions).retain(|mission, _| has_pane((*mission).into()));
        self.rooms
            .retain(|project, _| has_pane(Content::Room { project: *project }));
        (self.filters).retain(|pane, _| {
            all.iter()
                .any(|(id, _)| id == pane && panes.shown(*id).is_none())
        });
        (self.panes).retain(|pane, _| all.iter().any(|(id, _)| id == pane));
        let mode = desk.current().map(|session| session.mode);
        let shown = desk.shown().map(|content| (content, mode));
        let active = (panes.active(), shown);
        if active != self.active {
            self.has_moved = true;
            self.shows_other |= active.0 == self.active.0;
        }
        self.active = active;
    }

    /// The user has come back from a page, and the keyboard comes with them.
    pub fn come_back(&mut self, cx: &mut Context<Self>) {
        self.has_moved = true;
        cx.notify();
    }

    /// Whether the stage is about to claim the keyboard on the next frame.
    pub fn will_take_focus(&self, cx: &App) -> bool {
        let desk = self.desk.read(cx);
        let mode = desk.current().map(|session| session.mode);
        let shown = desk.shown().map(|content| (content, mode));
        self.has_moved || (desk.panes().active(), shown) != self.active
    }

    /// Leaves the keyboard to another part that the user has just stepped to.
    pub fn leave_focus(&mut self, cx: &mut Context<Self>) {
        self.follow(cx);
        self.has_moved = false;
        self.shows_other = false;
    }

    /// Gives the keyboard to the active pane. False if nothing there can take it.
    pub fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let shown = self.active.1.map(|(content, _)| content);
        if let Some(Content::Session(session)) = shown {
            let view = self.session(session, window, cx);
            view.update(cx, |view, cx| view.take_focus(window, cx));
            return true;
        }
        if let Some(Content::Room { project }) = shown {
            let view = self.room(project, window, cx);
            view.update(cx, |view, cx| view.take_focus(window, cx));
            return true;
        }
        if let Some(Content::Page(session, page)) = shown {
            let view = self.page(session, page, window, cx);
            window.focus(&view.focus_handle(cx), cx);
            return true;
        }
        let Some(frame) = self.panes.get(&self.active.0) else {
            return false;
        };
        window.focus(&frame.content, cx);
        window.focus_next(cx);
        frame.focus.contains_focused(window, cx)
    }

    fn session(
        &mut self,
        session: SessionId,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<SessionView> {
        let open = || views::session(session, &self.desk, window, cx);
        self.sessions.entry(session).or_insert_with(open).clone()
    }

    fn room(&mut self, project: ProjectId, window: &mut Window, cx: &mut App) -> Entity<RoomView> {
        let desk = self.desk.clone();
        let open = || cx.new(|cx| RoomView::new(project, &desk, window, cx));
        self.rooms.entry(project).or_insert_with(open).clone()
    }

    fn page(
        &mut self,
        session: SessionId,
        page: PageId,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<PageView> {
        let desk = self.desk.clone();
        let open = || cx.new(|cx| PageView::new(page, &desk, window, cx));
        self.pages
            .entry((session, page))
            .or_insert_with(open)
            .clone()
    }

    /// The view of something that has been drawn already.
    fn view(&self, content: Content) -> Option<AnyView> {
        Some(match content {
            Content::Session(session) => self.sessions.get(&session)?.clone().into(),
            Content::Page(session, page) => self.pages.get(&(session, page))?.clone().into(),
            Content::Mission { mission } => self.missions.get(&mission)?.clone().into(),
            Content::Room { project } => self.rooms.get(&project)?.clone().into(),
        })
    }

    fn frame(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) -> &mut Frame {
        self.panes.entry(pane).or_insert_with(|| {
            let focus = cx.focus_handle();
            Frame {
                _entered: cx.on_focus_in(&focus, window, move |stage, _, cx| {
                    stage.activate(pane, cx);
                }),
                focus,
                content: cx.focus_handle(),
                place: Bounds::default(),
                way: None,
            }
        })
    }

    fn activate(&self, pane: PaneId, cx: &mut App) {
        self.desk.update(cx, |desk, cx| {
            if desk.panes().active() != pane {
                desk.arrange(|panes, _| panes.activate(pane), cx);
            }
        });
    }

    /// Goes to the next pane in the order in which one reads, or to the one before. False if
    /// there is none.
    pub fn step(&self, step: isize, cx: &mut App) -> bool {
        let panes: Vec<_> = {
            let panes = self.desk.read(cx).panes().all();
            panes.into_iter().map(|(pane, _)| pane).collect()
        };
        let here = panes.iter().position(|pane| *pane == self.active.0);
        let next = here.and_then(|here| panes.get(here.checked_add_signed(step)?));
        if let Some(next) = next {
            self.activate(*next, cx);
        }
        next.is_some()
    }

    /// Goes to the first pane, or to the last.
    pub fn enter(&self, at_end: bool, cx: &mut App) {
        let panes = self.desk.read(cx).panes().all();
        let pane = if at_end { panes.last() } else { panes.first() };
        if let Some(pane) = pane.map(|(pane, _)| *pane) {
            self.activate(pane, cx);
        }
    }

    /// The arrangement as it is, or as it would be if the user dropped now what they drag. Then
    /// the active pane is the one that is dragged.
    fn arrangement(&self, room: &Room, cx: &App) -> (Panes<Content>, bool) {
        let panes = self.desk.read(cx).panes();
        let Some((held, target)) = self.dragged else {
            return (panes.clone(), false);
        };
        let mut then = panes.clone();
        if let Some(target) = target {
            held.put(&mut then, target);
            if then.has_room(room) {
                return (then, true);
            }
            then = panes.clone();
        }
        match held {
            // It has left its place, but not for another one.
            Held::Pane(pane) => then.activate(pane),
            Held::Content(_) => return (then, false),
        }
        (then, true)
    }

    fn lay_out(
        &mut self,
        area: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Placed> {
        let room = room(area, cx);
        Desk::note_room(&self.desk, room, cx);
        let (panes, is_dragging) = self.arrangement(&room, cx);
        let layout = panes.layout(&room);
        // Who changes the size of the window or drags a border wants to see it follow at once.
        let slides = area == self.area && !self.resizes && !cx.reduce_motion();
        self.area = area;

        let now = cx.background_executor().now();
        let mut placed = Vec::new();
        let mut is_moving = false;
        let mut ringed = None;
        for (pane, place) in &layout.panes {
            let is_dragged = is_dragging && *pane == panes.active();
            let frame = self.frame(*pane, window, cx);
            let is_new = frame.place == Bounds::default();
            frame.go_to(*place, slides && !is_new && !is_dragged, now);
            let (bounds, moves) = frame.bounds(now);
            is_moving |= moves;
            if is_dragged {
                placed.push((here(cx), bounds));
                continue;
            }
            let is_ringed = !panes.is_alone() && *pane == panes.active();
            let shows = panes.shown(*pane).copied();
            let content = self.pane(*pane, shows, *place, window, cx);
            placed.push((content, bounds));
            if is_ringed {
                ringed = Some((ring(cx), bounds.dilate(cx.pixels(RING))));
            }
        }
        placed.extend(ringed);
        if is_moving {
            window.request_animation_frame();
        }
        if !is_dragging {
            let borders = self.borders(layout, cx);
            placed.extend(borders);
        }
        placed
    }

    /// A pane with its header. Its content has the size it will keep, also while the pane is on
    /// its way there.
    fn pane(
        &mut self,
        pane: PaneId,
        shows: Option<Content>,
        place: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = cx.language();
        let size = place.size;
        let seat = {
            let desk = self.desk.read(cx);
            let has_side = desk.side().is_some() && !desk.is_side_covering();
            let is_at_top = place.top() - self.area.top() < px(1.);
            Seat {
                width: cx.points(size.width),
                is_pointed: self.pointed == Some(pane),
                is_first: is_at_top && place.left() - self.area.left() < px(1.),
                is_last: is_at_top && !has_side && self.area.right() - place.right() < px(1.),
            }
        };
        let title = pane::title_of(shows, self.desk.read(cx), cx).spoken();
        let is_alone = self.desk.read(cx).panes().is_alone();
        let top_h = pane::header_height(shows);
        let header = pane::header(&self.desk, pane, seat, cx)
            .id("header")
            .test_support();
        let header = match is_alone {
            true => moves_window(header, top_h).into_any_element(),
            false => {
                let (desk, stage) = (self.desk.clone(), cx.weak_entity());
                let view = shows.and_then(|content| self.view(content));
                let seen = view.map(|view| Seen {
                    view,
                    size: gpui_kit::size(size.width, size.height - cx.pixels(top_h)),
                });
                header
                    .cursor_grab()
                    .on_drag(
                        Held::Pane(pane),
                        move |held: &Held, grip, _: &mut Window, cx: &mut App| {
                            let held = *held;
                            stage
                                .update(cx, |stage, _| stage.dragged = Some((held, None)))
                                .ok();
                            Ghost::new(&desk, shows, seen.clone(), grip.x, cx)
                        },
                    )
                    .into_any_element()
            }
        };
        let content = match shows {
            Some(Content::Session(session)) => {
                let view = AnyView::from(self.session(session, window, cx));
                view.cached(StyleRefinement::default().size_full())
                    .into_any_element()
            }
            Some(Content::Page(session, page)) => {
                let view = self.page(session, page, window, cx);
                let web = self.desk.read(cx).web();
                div()
                    .v_flex()
                    .size_full()
                    .child(div().flex_1().min_h_0().child(view))
                    .children(views::notes(session, web, cx))
                    .into_any_element()
            }
            Some(Content::Mission { mission }) => {
                let open = || cx.new(|cx| MissionView::new(mission, &self.desk, cx));
                let view = self.missions.entry(mission).or_insert_with(open);
                AnyView::from(view.clone())
                    .cached(StyleRefinement::default().size_full())
                    .into_any_element()
            }
            Some(Content::Room { project }) => {
                let view = self.room(project, window, cx);
                AnyView::from(view)
                    .cached(StyleRefinement::default().size_full())
                    .into_any_element()
            }
            None if is_alone => {
                let where_they_are = match self.desk.read(cx).keys(Shortcut::Search).first() {
                    Some(keys) => l.pick_or_search(&keys.to_string()).into(),
                    None => SharedString::from(l.pick_session()),
                };
                let trusted = self
                    .desk
                    .read(cx)
                    .workbench()
                    .projects
                    .iter()
                    .find(|p| p.trusted)
                    .map(|p| p.id);
                let desk_project = self.desk.clone();
                let desk_session = self.desk.clone();
                let primary = match trusted {
                    Some(project) => main_button("empty-open-project", l.open_project()).on_click(
                        move |_, _, cx| {
                            desk_project.update(cx, |desk, cx| {
                                desk.open(Content::Room { project }, cx);
                            });
                        },
                    ),
                    None => main_button("empty-add-project", l.add_a_project()).on_click(
                        move |_, _, cx| {
                            desk_project.update(cx, |desk, cx| desk.go(Page::Projects, cx));
                        },
                    ),
                };
                let actions = div().h_flex().gap(pt(8.)).mt(pt(8.)).child(primary).child(
                    button("empty-new-session", l.new_session()).on_click(move |_, window, cx| {
                        views::new_session::open(&desk_session, window, cx);
                    }),
                );
                empty_state(l.no_session_open(), where_they_are, cx)
                    .size_full()
                    .child(actions)
                    .into_any_element()
            }
            None => {
                let filter = self
                    .filters
                    .entry(pane)
                    .or_insert_with(|| {
                        let input = cx.new(|cx| InputState::new(window, cx));
                        cx.observe(&input, |_, _, cx| cx.notify()).detach();
                        input
                    })
                    .clone();
                pane::chooser(&self.desk, pane, &filter, cx).into_any_element()
            }
        };
        let frame = self.frame(pane, window, cx);
        let (focus, below) = (frame.focus.clone(), frame.content.clone());
        div()
            .id(("pane", pane.number()))
            .role(Role::Group)
            .aria_label(title)
            .test_support()
            .track_focus(&focus)
            .size_full()
            .pane(cx)
            .overflow_hidden()
            .on_hover(cx.listener(move |stage, is_over, _, cx| {
                match is_over {
                    true => stage.pointed = Some(pane),
                    false if stage.pointed == Some(pane) => stage.pointed = None,
                    false => return,
                }
                cx.notify();
            }))
            .capture_any_mouse_down(cx.listener(move |stage, _, _, cx| stage.activate(pane, cx)))
            .child(
                div()
                    .v_flex()
                    .w(size.width)
                    .h(size.height)
                    .child(header)
                    .child(div().flex_1().min_h_0().track_focus(&below).child(content)),
            )
            .into_any_element()
    }

    /// The gaps between the panes, by which their sizes are changed.
    fn borders(&self, layout: Layout, cx: &App) -> impl Iterator<Item = Placed> + use<> {
        const STEP: Rems = pt(16.);
        let p = cx.palette();
        let (blue, line) = (p.blue.sign, p.strong_line);
        let (step, name) = (cx.pixels(STEP), cx.language().border_between_panes());
        let desk = self.desk.clone();
        layout
            .borders
            .into_iter()
            .enumerate()
            .map(move |(nth, border)| {
                let bounds = border.bounds;
                let is_beside = border.axis == Axis::Horizontal;
                let drag = {
                    let (desk, border) = (desk.clone(), border.clone());
                    move |by: Pixels, cx: &mut App| {
                        desk.update(cx, |desk, cx| {
                            desk.arrange(|panes, _| panes.drag(&border, by), cx);
                        });
                    }
                };
                let even_out = {
                    let (desk, border) = (desk.clone(), border.clone());
                    move |cx: &mut App| {
                        desk.update(cx, |desk, cx| {
                            desk.arrange(|panes, _| panes.even_out(&border), cx);
                        });
                    }
                };
                let group = SharedString::from(format!("border-{nth}"));
                let mark = div()
                    .id("mark")
                    .rounded_full()
                    .map(|mark| match is_beside {
                        true => mark.w(pt(3.)).h_full(),
                        false => mark.h(pt(3.)).w_full(),
                    })
                    .group_hover(group.clone(), |mark| mark.bg(line))
                    .group_active(group.clone(), |mark| mark.bg(blue));
                let element = div()
                    .id(("border", nth))
                    .role(Role::Splitter)
                    .aria_label(name)
                    .aria_orientation(match is_beside {
                        true => Orientation::Vertical,
                        false => Orientation::Horizontal,
                    })
                    .test_support()
                    .focusable()
                    .tab_index(0)
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|element| match is_beside {
                        true => element.cursor_col_resize().py(pt(12.)),
                        false => element.cursor_row_resize().px(pt(12.)),
                    })
                    .group(group)
                    .child(mark)
                    .focus_visible(move |element| element.bg(blue).rounded_full())
                    .on_click(move |event, _, cx| {
                        if event.click_count() == 2 {
                            even_out(cx);
                        }
                    })
                    .on_key_down(move |event, _, cx| {
                        let by = match event.keystroke.key.as_str() {
                            "left" if is_beside => -step,
                            "right" if is_beside => step,
                            "up" if !is_beside => -step,
                            "down" if !is_beside => step,
                            _ => return,
                        };
                        cx.stop_propagation();
                        drag(by, cx);
                    })
                    .on_drag(Grabbed(border), |_, _, _, cx| cx.new(|_| EmptyView));
                (element.into_any_element(), bounds)
            })
    }
}

/// What an area offers to the panes.
pub fn room(area: Bounds<Pixels>, cx: &App) -> Room {
    Room {
        area,
        gap: cx.pixels(GAP),
        least: size(cx.pixels(LEAST.width), cx.pixels(LEAST.height)),
    }
}

/// The ring around the active pane.
fn ring(cx: &App) -> AnyElement {
    div()
        .size_full()
        .rounded(radius::PANE + RING)
        .border(RING)
        .border_color(cx.palette().blue.sign)
        .into_any_element()
}

/// The place where what is dragged will stand.
fn here(cx: &App) -> AnyElement {
    let p = cx.palette();
    let words = cx.language().put_it_here();
    div()
        .size_full()
        .h_flex()
        .justify_center()
        .gap(pt(8.))
        .rounded(radius::PANE)
        .bg(p.place)
        .text_color(p.blue.text)
        .list()
        .child(Icon::TwoPanes.regular())
        .child(spoken(words))
        .into_any_element()
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.dragged = None;
            self.resizes = false;
        }
        let stage = cx.entity();
        // What the user types belongs to the dialog that is open. This waits until it is closed.
        if self.has_moved && !window.has_active_dialog(cx) {
            self.has_moved = false;
            let shows_other = std::mem::take(&mut self.shows_other);
            let pane = self.frame(self.active.0, window, cx).focus.clone();
            // Whoever has gone there with the keyboard has it where they want it, unless that has
            // made way for something else.
            if shows_other || !pane.contains_focused(window, cx) {
                let stage = stage.clone();
                window.defer(cx, move |window, cx| {
                    stage.update(cx, |stage, cx| stage.take_focus(window, cx));
                });
            }
        }
        div()
            .id("stage")
            .role(Role::Region)
            .aria_label(cx.language().open_sessions())
            .test_support()
            .size_full()
            .on_drag_move::<Held>(cx.listener(|stage, event: &DragMoveEvent<Held>, _, cx| {
                let held = *event.drag(cx);
                let desk = stage.desk.read(cx);
                let target = desk.target(event.event.position);
                let dragged = Some((held, target));
                if stage.dragged != dragged {
                    stage.dragged = dragged;
                    cx.notify();
                }
            }))
            .on_drag_move::<Grabbed>(cx.listener(|stage, event: &DragMoveEvent<Grabbed>, _, cx| {
                let Grabbed(border) = event.drag(cx);
                let axis = border.axis;
                let by = event.event.position.along(axis) - border.bounds.center().along(axis);
                let border = border.clone();
                stage.resizes = true;
                stage.desk.update(cx, |desk, cx| {
                    desk.arrange(|panes, _| panes.drag(&border, by), cx);
                });
            }))
            .on_drop::<Held>(cx.listener(|stage, held: &Held, _, cx| {
                if let Some((_, Some(target))) = stage.dragged.take() {
                    let held = *held;
                    (stage.desk).update(cx, |desk, cx| {
                        desk.arrange(|panes, _| held.put(panes, target), cx);
                    });
                }
                cx.notify();
            }))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let mut placed =
                            stage.update(cx, |stage, cx| stage.lay_out(bounds, window, cx));
                        for (element, bounds) in &mut placed {
                            let space = bounds.size.map(AvailableSpace::Definite);
                            element.prepaint_as_root(bounds.origin, space, window, cx);
                        }
                        placed
                    },
                    |_, placed, window, cx| {
                        for (mut element, _) in placed {
                            element.paint(window, cx);
                        }
                    },
                )
                .size_full(),
            )
    }
}
