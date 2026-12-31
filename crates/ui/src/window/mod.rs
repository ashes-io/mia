//! mia's window: a view of what mia knows, which sends out what the user wants done.

mod column;
pub mod desk;
mod divider;
pub mod entries;
mod frame;
pub mod keys;
pub mod landing;
mod leaving;
pub(crate) mod navigation;
mod news;
mod palette;
pub mod pane;
mod panes;
mod refusal;
pub(crate) mod search;
mod side;
pub(crate) mod side_custody;
mod stage;
pub mod tell;
#[cfg(test)]
mod titlebar_tests;
mod trouble;
mod warning;
pub mod words;

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui_kit::{
    base::FocusTrapElement as _,
    component::{ActiveTheme as _, StyledExt as _, TitleBar, WindowExt as _, window_corner_radii},
    prelude::*,
    *,
};
use mia_domain::{Matter, Refused, Trouble, Workbench};

use self::{
    column::Column,
    desk::{Covers, Desk, Frame, remembered_frame},
    divider::Divider,
    palette::Goal,
    pane::Content,
    panes::{Edge, PaneId, Panes, Room},
    side::Side,
    stage::Stage,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Measures as _, PLAIN, Surfaces as _,
    TextSize as _, Zoom, find_pictures, height, pt, terminal::FindText, views::Pages,
};

pub(crate) use self::frame::{column_button, moves_window, window_buttons};
pub use self::{
    desk::Page,
    frame::PageHeader,
    warning::{Away, Warning},
};

actions!(
    mia,
    [
        /// Opens the field that finds and does everything.
        Search,
        /// Goes to where a task begins.
        NewSession,
        /// Goes to the next thing that waits for the user, or else to the next session with news.
        NextForYou,
        /// Closes the active pane. What it shows goes on.
        ClosePane,
        /// Goes to the pane that was active before, or to the one that was longest ago.
        PaneBefore,
        PaneLongAgo,
        /// Divide the active pane.
        DivideRight,
        DivideDown,
        /// Lets the active pane fill the content area, or go back to its place.
        FillArea,
        ToggleColumn,
        ToggleSide,
        OpenSettings,
        /// Moves the keyboard to the next part of the window.
        NextPart,
        PreviousPart,
        /// Goes to the next group of changed lines in a review, also into the next file.
        NextChange,
        PreviousChange,
        /// Make everything larger, smaller, or as large as usual.
        Larger,
        Smaller,
        UsualSize,
        /// Ends mia with everything it runs.
        Quit,
    ]
);

/// Goes to what waits for the user (0) or to the nth bot.
#[derive(Action, Clone, PartialEq)]
#[action(namespace = mia, no_json)]
struct GoTo(usize);

/// Gives the answer with this number to what the active pane asks.
#[derive(Action, Clone, PartialEq)]
#[action(namespace = mia, no_json)]
struct GiveAnswer(usize);

/// Goes to the pane that lies there.
#[derive(Action, Clone, PartialEq)]
#[action(namespace = mia, no_json)]
struct ToPane(Edge);

/// Moves the active pane there.
#[derive(Action, Clone, PartialEq)]
#[action(namespace = mia, no_json)]
struct PushPane(Edge);

/// Below this width in points the side panel covers the stage.
const WIDE: f32 = 1100.;
/// Below this width the column covers it too, when it is asked for.
pub(crate) const MEDIUM: f32 = 860.;

const COLUMN_WIDTHS: divider::Widths = 200. ..=400.;
const SIDE_WIDTHS: divider::Widths = 260. ..=600.;
const STAGE_WIDTH: f32 = 400.;
/// How far everything is from the edge of the window.
const MARGIN: f32 = 8.;

pub(crate) fn init(cx: &mut App) {
    keys::init(cx);
}

fn bounds(frame: Option<Frame>, cx: &App) -> WindowBounds {
    let usual = || WindowBounds::centered(None, size(px(1400.), px(860.)), cx);
    let Some(frame) = frame else {
        return usual();
    };
    let bounds = Bounds::new(
        point(px(frame.x), px(frame.y)),
        size(px(frame.width), px(frame.height)),
    );
    // The screen it was on may be gone.
    let displays = cx.displays();
    if !displays.is_empty() && !displays.iter().any(|it| it.bounds().intersects(&bounds)) {
        return usual();
    }
    match frame.maximized {
        true => WindowBounds::Maximized(bounds),
        false => WindowBounds::Windowed(bounds),
    }
}

/// What mia's window shows.
pub struct MainWindow {
    host: Rc<dyn Host>,
    content: Result<Parts, Trouble>,
    focus: FocusHandle,
    handle: AnyWindowHandle,
}

/// The parts of the window, from left to right.
struct Parts {
    desk: Entity<Desk>,
    column: Entity<Column>,
    stage: Entity<Stage>,
    side: Entity<Side>,
    page: Option<(Page, AnyView)>,
    pages: Pages,
    /// Where the keyboard goes when it enters the column, the stage and the panel.
    focus: [FocusHandle; 3],
    /// A part the user stepped to with `F6` before its first frame was drawn.
    pending_focus: Rc<Cell<Option<usize>>>,
    /// The part that covers the stage. It has the keyboard until it is put away, so that nobody
    /// works with controls they cannot see.
    covering: Option<usize>,
}

const COLUMN: usize = 0;
const STAGE: usize = 1;
const SIDE: usize = 2;

impl MainWindow {
    /// Opens mia's window with what the user has `followed` a notice for, or else the way it was
    /// left. `state` is what mia knows, or why it knows nothing; whatever changes is shown with
    /// [`Self::show`].
    pub fn open(
        state: Result<Arc<Workbench>, Trouble>,
        host: impl Host,
        followed: Option<Matter>,
        cx: &mut App,
    ) -> Task<Result<Entity<Self>>> {
        let frame = state.as_deref().ok().and_then(remembered_frame);
        let options = WindowOptions {
            window_bounds: Some(bounds(frame, cx)),
            window_min_size: Some(size(px(420.), px(320.))),
            // Where the desktop allows it, the title bar is mia's own.
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some("mia".into()),
            ..TitleBar::window_options()
        };
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title(&window_title(&host));
            // The bounds alone say where the window returns to, but do not maximize it.
            if frame.is_some_and(|frame| frame.maximized) && !window.is_maximized() {
                window.zoom_window();
            }
            cx.new(|cx| {
                let this = Self::new(state, host, window, cx);
                // It is there from the first frame on, so that keys go there.
                if followed.is_some() {
                    this.follow(followed, window, cx);
                }
                this
            })
        });
        cx.activate(true);
        cx.spawn(async |_| Ok(opening.await?.1))
    }

    fn new(
        state: Result<Arc<Workbench>, Trouble>,
        host: impl Host,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.observe_window_bounds(window, |this, window, cx| {
            let frame = frame(window);
            if let Ok(parts) = &this.content {
                parts.desk.update(cx, |desk, cx| desk.set_frame(frame, cx));
            }
            cx.notify();
        })
        .detach();
        // Keys work only while something in the window has the keyboard.
        cx.on_focus_lost(window, |this, window, cx| {
            let nearest = window.focus_lost_restore_target(cx);
            window.focus(&nearest.unwrap_or_else(|| this.focus.clone()), cx);
        })
        .detach();
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let parts = this.read_with(cx, |this, _| this.desk().cloned());
            match parts {
                Ok(Some(desk)) => leaving::may_close(&desk, window, cx),
                _ => true,
            }
        });
        let host: Rc<dyn Host> = Rc::new(host);
        let pictures = host.clone();
        find_pictures(move |id, cx| pictures.picture(None, id, cx), cx);
        let content = state.map(|workbench| Parts::new(workbench, host.clone(), cx));
        Self {
            host,
            content,
            focus,
            handle: window.window_handle(),
        }
    }

    /// The window that shows this.
    pub fn handle(&self) -> AnyWindowHandle {
        self.handle
    }

    /// Shows what mia knows now, or why it cannot go on.
    pub fn show(&mut self, state: Result<Arc<Workbench>, Trouble>, cx: &mut Context<Self>) {
        match (state, &self.content) {
            (Ok(workbench), Ok(parts)) => {
                (parts.desk).update(cx, |desk, cx| desk.show(workbench, cx));
            }
            (Ok(workbench), Err(_)) => {
                self.content = Ok(Parts::new(workbench, self.host.clone(), cx));
            }
            (Err(trouble), _) => self.content = Err(trouble),
        }
        cx.notify();
    }

    /// Tells the user something about mia itself, until they have read it.
    pub fn warn(&mut self, warning: Warning, cx: &mut Context<Self>) {
        self.at_desk(cx, |desk, cx| desk.warn(warning, cx));
    }

    /// Says that the service is gone and what becomes of it, or, with `None`, that it is there.
    /// What the window shows stays as it was.
    pub fn miss_service(&mut self, away: Option<Away>, cx: &mut Context<Self>) {
        self.at_desk(cx, |desk, cx| desk.miss_service(away, cx));
    }

    /// Notes that the number of commands waiting on a remote line has changed.
    pub fn note_waiting(&mut self, cx: &mut Context<Self>) {
        self.at_desk(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Flushes any unsaved window memory (panes, drafts, layout) onto the current host before
    /// switching environments.
    pub fn flush_memory(&mut self, cx: &mut Context<Self>) -> Option<Task<Result<(), Refused>>> {
        let parts = self.content.as_ref().ok()?;
        parts.desk.update(cx, |desk, cx| desk.flush_memory(cx))
    }

    /// Replaces the service behind this window cleanly without closing or recreating the window.
    pub fn reconnect(
        &mut self,
        state: Result<Arc<Workbench>, Trouble>,
        host: impl Host,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.close_all_dialogs(cx);
        if let Ok(parts) = &self.content {
            parts.desk.update(cx, |desk, cx| desk.clear_keys(cx));
        }
        let host: Rc<dyn Host> = Rc::new(host);
        let pictures = host.clone();
        find_pictures(move |id, cx| pictures.picture(None, id, cx), cx);
        window.set_window_title(&window_title(&*host));
        self.host = host.clone();
        self.content = state.map(|workbench| Parts::new(workbench, host, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Updates the window title and re-renders views after the client's saved environment list
    /// changes (for example, renaming or removing an inactive remote).
    pub fn note_environments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.set_window_title(&window_title(&*self.host));
        self.at_desk(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Shows a page, such as the projects after one was added from outside.
    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.at_desk(cx, |desk, cx| desk.go(page, cx));
    }

    /// Shows what the user has followed a notice for, or else everything that needs them.
    pub fn follow(&self, matter: Option<Matter>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(desk) = self.desk() {
            let goal = matter.map_or(Goal::Go(Page::Inbox), Goal::from);
            palette::pursue(goal, desk, window, cx);
        }
    }

    /// Ends mia. If that cuts something off, the user is asked first.
    pub fn quit(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.desk().cloned() {
            // What is asked is drawn with the window, which has to be free for that.
            Some(desk) => window.defer(cx, move |window, cx| leaving::quit(&desk, window, cx)),
            None => self.host.quit(cx),
        }
    }

    fn desk(&self) -> Option<&Entity<Desk>> {
        Some(&self.content.as_ref().ok()?.desk)
    }
}

fn window_title(host: &dyn Host) -> String {
    match host.remote_line() {
        Some(line) => format!("Mia — {}", line.service_name),
        None => "Mia".into(),
    }
}

/// A part of the window that is drawn anew only when something in it has changed, and not with
/// every word that an agent writes elsewhere.
fn kept<V: Render>(part: &Entity<V>) -> impl IntoElement {
    part.clone().cached(StyleRefinement::default().size_full())
}

fn frame(window: &Window) -> Frame {
    // With the shadow, if mia draws one, because a window is opened with it too.
    let bounds = window.window_bounds();
    let maximized = !matches!(bounds, WindowBounds::Windowed(_));
    let bounds = bounds.get_bounds();
    Frame {
        x: bounds.origin.x.into(),
        y: bounds.origin.y.into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
        maximized,
    }
}

impl Parts {
    fn new(workbench: Arc<Workbench>, host: Rc<dyn Host>, cx: &mut Context<MainWindow>) -> Self {
        let desk = cx.new(|cx| Desk::new(workbench, host, cx));
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        let column = cx.new(|cx| Column::new(&desk, cx));
        cx.observe(&column, |_, _, cx| cx.notify()).detach();
        let focus = std::array::from_fn(|_| cx.focus_handle());
        Self {
            column,
            stage: cx.new(|cx| Stage::new(&desk, cx)),
            side: cx.new(|cx| Side::new(&desk, cx)),
            page: None,
            pages: Pages::default(),
            focus,
            pending_focus: Rc::new(Cell::new(None)),
            covering: None,
            desk,
        }
    }

    /// Moves the keyboard to the first control of another part. Each pane counts as one.
    fn walk(&self, step: isize, window: &mut Window, cx: &mut App) {
        let will_focus_stage =
            self.desk.read(cx).page().is_none() && self.stage.read(cx).will_take_focus(cx);
        let here = self
            .pending_focus
            .get()
            .or_else(|| (self.focus.iter()).position(|part| part.contains_focused(window, cx)))
            .or_else(|| will_focus_stage.then_some(STAGE));
        if here == Some(STAGE) && self.stage.update(cx, |stage, cx| stage.step(step, cx)) {
            self.pending_focus.set(None);
            return;
        }
        let count = self.focus.len() as isize;
        let from = here.map_or(if step > 0 { -1 } else { count }, |here| here as isize);
        // Parts that are not on screen now cannot take the keyboard.
        for nth in 1..=count {
            let nth = (from + nth * step).rem_euclid(count) as usize;
            if nth == STAGE && !self.desk.read(cx).is_side_wide() {
                self.pending_focus.set(None);
                self.desk.update(cx, Desk::put_column_away);
                self.desk.update(cx, Desk::uncover_sessions);
                let stage = self.stage.clone();
                stage.update(cx, |stage, cx| stage.enter(step < 0, cx));
                if stage.update(cx, |stage, cx| stage.take_focus(window, cx)) {
                    return;
                }
            }
            let part = &self.focus[nth];
            window.focus(part, cx);
            window.focus_next(cx);
            if part.contains_focused(window, cx) {
                self.pending_focus.set(None);
                self.stage.update(cx, Stage::leave_focus);
                return;
            }
            let is_coming = {
                let state = self.desk.read(cx);
                match nth {
                    COLUMN => state.has_column() || state.is_column_drawn(),
                    SIDE => state.page().is_none() && state.side().is_some(),
                    _ => false,
                }
            };
            if is_coming {
                self.pending_focus.set(Some(nth));
                self.stage.update(cx, Stage::leave_focus);
                window.focus(part, cx);
                window.refresh();
                return;
            }
        }
    }

    /// Gives the answer with this number in the active pane, unless something lies over it: nobody
    /// allows what they cannot see.
    fn give_answer(&self, number: usize, window: &mut Window, cx: &mut App) {
        let is_in_sight = self.desk.read(cx).page().is_none() && self.covering.is_none();
        if is_in_sight && !window.has_active_dialog(cx) {
            self.stage
                .update(cx, |stage, cx| stage.give_answer(number, cx));
        }
    }

    /// Puts away what covers the stage, unless the keyboard is somewhere else.
    fn escape(&self, window: &mut Window, cx: &mut App) {
        if self.desk.read(cx).is_side_wide() {
            if self.focus[SIDE].contains_focused(window, cx) {
                self.desk.update(cx, Desk::toggle_side_width);
            }
            return;
        }
        if self.covering == Some(SIDE) && self.focus[SIDE].contains_focused(window, cx) {
            self.desk.update(cx, Desk::uncover_sessions);
            return;
        }
        if self.desk.read(cx).is_column_drawn() {
            self.desk.update(cx, Desk::put_column_away);
            return;
        }
        if window.has_active_dialog(cx) {
            return;
        }
        let state = self.desk.read(cx);
        if state
            .page()
            .is_some_and(|page| page != Page::Start || !state.is_new())
        {
            self.desk.update(cx, Desk::show_panes);
        }
    }

    /// Notes which part covers the stage now, and gives it the keyboard when it is new there. That
    /// waits as long as a dialog has the keyboard.
    fn cover(&mut self, part: Option<usize>, window: &mut Window, cx: &mut App) {
        if self.covering == part || window.has_active_dialog(cx) {
            return;
        }
        self.covering = part;
        if let Some(part) = part {
            let part = self.focus[part].clone();
            window.defer(cx, move |window, cx| {
                window.focus(&part, cx);
                window.focus_next(cx);
            });
        }
    }

    /// The column, a page or the panes, and the side panel, as far as there is room.
    fn main(&mut self, window: &mut Window, cx: &mut Context<MainWindow>) -> Div {
        let room = cx.points(window.viewport_size().width);
        let covers = Covers {
            column: room < MEDIUM,
            side: room < WIDE,
        };
        Desk::note_covers(&self.desk, covers, cx);
        let state = self.desk.read(cx);
        let page = state.page();
        let has_side = page.is_none() && state.side().is_some();
        let is_wide = has_side && state.is_side_wide();
        let (has_column, shows_start) = (state.has_column(), state.shows_start());
        let covering = match state.is_column_drawn() {
            true => Some(COLUMN),
            false if has_side && (covers.side || is_wide) => Some(SIDE),
            false => None,
        };
        self.cover(covering, window, cx);
        if let Some(nth) = self.pending_focus.get() {
            let is_shown = match nth {
                COLUMN => has_column || covering == Some(COLUMN),
                SIDE => has_side,
                _ => false,
            };
            if !is_shown || window.has_active_dialog(cx) {
                self.pending_focus.set(None);
            } else {
                let part = self.focus[nth].clone();
                let pending = self.pending_focus.clone();
                window.defer(cx, move |window, cx| {
                    window.focus(&part, cx);
                    window.focus_next(cx);
                    if part.contains_focused(window, cx) && !part.is_focused(window) {
                        pending.set(None);
                    } else {
                        window.focus(&part, cx);
                        window.request_animation_frame();
                    }
                });
            }
        }
        let content = match page {
            Some(page) => self.page(page, window, cx),
            None => {
                let comes_back = self.page.take().is_some();
                match shows_start {
                    true => {
                        let start = self.pages.start(&self.desk, window, cx);
                        self.on_stage(self.start_frame(start), cx)
                    }
                    false => {
                        if comes_back {
                            self.stage.update(cx, Stage::come_back);
                        }
                        div().size_full().child(self.stage.clone())
                    }
                }
            }
        };
        let content = match is_wide {
            true => (self.part(SIDE).pane(cx).overflow_hidden()).child(kept(&self.side)),
            false => self.part(STAGE).child(content),
        };
        let content = content.flex_1().min_w_0();
        let main = div()
            .relative()
            .flex()
            .size_full()
            .p(pt(MARGIN))
            .when(has_column, |main| main.children(self.column(cx)))
            .child(content)
            .when(has_side && !covers.side && !is_wide, |main| {
                main.children(self.side(room, has_column, cx))
            });
        match covering {
            Some(part) if !(is_wide && part == SIDE) => main.children(self.cover_with(part, cx)),
            _ => main,
        }
    }

    fn part(&self, nth: usize) -> Div {
        div().h_full().track_focus(&self.focus[nth])
    }

    fn start_frame(&self, start: AnyView) -> Div {
        let top = PageHeader::nameless(&self.desk);
        let start = div().flex_1().min_h_0().child(start);
        div().v_flex().size_full().child(top).child(start)
    }

    fn page(&mut self, page: Page, window: &mut Window, cx: &mut App) -> Div {
        let view = match self.page.take() {
            Some((open, view)) if open == page => view,
            _ => self.pages.open(page, &self.desk, window, cx),
        };
        self.page = Some((page, view.clone()));
        match page {
            Page::Start => self.on_stage(self.start_frame(view), cx),
            _ => self.on_stage(view, cx),
        }
    }

    fn on_stage(&self, view: impl IntoElement, cx: &App) -> Div {
        // The panes will have this place, and what is opened from here may get one of its own.
        let desk = self.desk.clone();
        let measure = canvas(
            move |area, _, cx| {
                let room = stage::room(area, cx);
                Desk::note_room(&desk, room, cx);
            },
            |_, (), _, _| {},
        );
        div()
            .relative()
            .size_full()
            .pane(cx)
            .overflow_hidden()
            .child(measure.absolute().size_full())
            .child(view)
    }

    /// The side column on the ground, and the gap by which its width is changed.
    fn column(&self, cx: &App) -> [AnyElement; 2] {
        let width = self.desk.read(cx).column_width();
        let desk = self.desk.clone();
        let edge = Divider {
            id: "column-edge",
            name: cx.language().side_column_width(),
            width,
            widths: COLUMN_WIDTHS,
            usual: 232.,
            before_part: false,
        };
        let edge = edge.on_resize(
            move |width, cx| desk.update(cx, |desk, cx| desk.set_column_width(width, cx)),
            cx,
        );
        let column = self.part(COLUMN).flex_none().w(pt(width));
        [
            column.child(kept(&self.column)).into_any_element(),
            edge.into_any_element(),
        ]
    }

    fn side(&self, room: f32, has_column: bool, cx: &App) -> [AnyElement; 2] {
        let state = self.desk.read(cx);
        let wanted = state.side_width();
        let column = if has_column {
            state.column_width() + MARGIN
        } else {
            0.
        };
        let desk = self.desk.clone();
        let edge = Divider {
            id: "side-edge",
            name: cx.language().side_panel_width(),
            width: wanted,
            widths: SIDE_WIDTHS,
            usual: 300.,
            before_part: true,
        };
        let edge = edge.on_resize(
            move |width, cx| desk.update(cx, |desk, cx| desk.set_side_width(width, cx)),
            cx,
        );
        // The panes keep their room; what is left is for the panel.
        let left = room - 3. * MARGIN - column - STAGE_WIDTH;
        let width = wanted.min(left.max(*SIDE_WIDTHS.start()));
        let side = self.part(SIDE).flex_none().w(pt(width)).pane(cx);
        [
            edge.into_any_element(),
            side.overflow_hidden()
                .child(kept(&self.side))
                .into_any_element(),
        ]
    }

    /// A part that has no room of its own lies over the others until it is put away.
    fn cover_with(&self, part: usize, cx: &App) -> Vec<AnyElement> {
        let p = cx.palette();
        let state = self.desk.read(cx);
        let place = |width: f32, view: AnyElement| {
            let content = div().size_full().child(view);
            div()
                .absolute()
                .top(pt(MARGIN))
                .bottom(pt(MARGIN))
                .w(pt(width))
                .max_w_full()
                .occlude()
                .floating(cx)
                .overflow_hidden()
                .child(content.focus_trap("covering", &self.focus[part]))
        };
        if part == SIDE {
            let side = place(state.side_width(), kept(&self.side).into_any_element());
            let side = side.right(pt(MARGIN)).bg(p.pane);
            return vec![side.into_any_element()];
        }
        let desk = self.desk.clone();
        let curtain = div()
            .id("curtain")
            .absolute()
            .inset_0()
            .occlude()
            .bg(cx.theme().overlay)
            .on_click(move |_, _, cx| desk.update(cx, Desk::put_column_away));
        let column = place(
            state.column_width() + 2. * MARGIN,
            kept(&self.column).into_any_element(),
        );
        let column = column.left(pt(MARGIN)).bg(p.ground).p(pt(MARGIN));
        vec![curtain.into_any_element(), column.into_any_element()]
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let corners = window_corner_radii(window, cx);
        let content = match &mut self.content {
            Err(trouble) => div()
                .v_flex()
                .size_full()
                .child(
                    TitleBar::new()
                        .h(height::HEADER)
                        .bg(p.ground)
                        .children(frame::debugged(&*self.host, cx)),
                )
                .child(div().flex_1().min_h_0().child(trouble::trouble(
                    trouble,
                    self.host.clone(),
                    cx,
                ))),
            Ok(parts) => {
                let main = parts.main(window, cx);
                let warning = warning::warning(&parts.desk, cx);
                let refusal = refusal::refusal(&parts.desk, cx);
                div()
                    .v_flex()
                    .size_full()
                    .children(
                        warning.map(|warning| div().flex_none().pt(pt(MARGIN)).child(warning)),
                    )
                    .child(div().flex_1().min_h_0().child(main))
                    .children(
                        refusal.map(|refusal| div().flex_none().pb(pt(MARGIN)).child(refusal)),
                    )
            }
        };
        let desk = self.content.as_ref().ok().map(|parts| parts.desk.read(cx));
        let context = match desk.is_some_and(Desk::takes_keys) {
            true => keys::ALL_KEYS,
            false => keys::KEYS,
        };
        content
            .id("window")
            .key_context(context)
            .track_focus(&self.focus)
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .bg(p.ground)
            .text_color(p.ink)
            .list()
            .font_weight(PLAIN)
            .capture_key_down(|event, window, cx| {
                // Whatever is dragged goes back to where it was.
                if event.keystroke.key == "escape" && cx.stop_active_drag(window) {
                    cx.stop_propagation();
                }
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if let Ok(parts) = &this.content
                    && event.keystroke.key == "escape"
                {
                    parts.escape(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Search, window, cx| {
                if let Ok(parts) = &this.content {
                    palette::open(&parts.desk, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NewSession, _, cx| {
                this.at_desk(cx, |desk, cx| desk.go(Page::Start, cx))
            }))
            .on_action(cx.listener(|this, _: &NextForYou, window, cx| {
                let desk = this.desk().cloned();
                let next = desk.and_then(|desk| desk.update(cx, |desk, _| desk.next_for_you()));
                if next.is_some() {
                    this.follow(next, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ClosePane, _, cx| {
                this.at_panes(cx, |panes, pane, _| panes.close(pane));
            }))
            .on_action(cx.listener(|this, _: &PaneBefore, _, cx| {
                this.at_panes(cx, |panes, _, _| panes.go_back());
            }))
            .on_action(cx.listener(|this, _: &PaneLongAgo, _, cx| {
                this.at_panes(cx, |panes, _, _| panes.go_far_back());
            }))
            .on_action(cx.listener(|this, _: &DivideRight, _, cx| {
                this.divide([Edge::Right, Edge::Bottom], cx);
            }))
            .on_action(cx.listener(|this, _: &DivideDown, _, cx| {
                this.divide([Edge::Bottom, Edge::Right], cx);
            }))
            .on_action(cx.listener(|this, _: &FillArea, _, cx| {
                this.at_panes(cx, |panes, _, _| panes.toggle_filled());
            }))
            .on_action(cx.listener(|this, ToPane(edge): &ToPane, _, cx| {
                this.at_panes(cx, |panes, pane, room| {
                    if let Some(neighbour) = panes.neighbour(pane, *edge, room) {
                        panes.activate(neighbour);
                    }
                });
            }))
            .on_action(cx.listener(|this, PushPane(edge): &PushPane, _, cx| {
                this.at_panes(cx, |panes, pane, room| panes.push(pane, *edge, room));
            }))
            .on_action(cx.listener(|this, _: &ToggleColumn, _, cx| {
                this.at_desk(cx, |desk, cx| desk.toggle_column(cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleSide, _, cx| {
                this.at_desk(cx, |desk, cx| desk.toggle_side(cx))
            }))
            .on_action(cx.listener(|this, _: &Larger, _, cx| {
                this.at_desk(cx, |desk, cx| desk.set_zoom(desk.zoom().larger(), cx))
            }))
            .on_action(cx.listener(|this, _: &Smaller, _, cx| {
                this.at_desk(cx, |desk, cx| desk.set_zoom(desk.zoom().smaller(), cx))
            }))
            .on_action(cx.listener(|this, _: &UsualSize, _, cx| {
                this.at_desk(cx, |desk, cx| desk.set_zoom(Zoom::default(), cx))
            }))
            .on_action(cx.listener(|this, _: &FindText, _, cx| this.at_desk(cx, Desk::find)))
            .on_action(cx.listener(|this, _: &NextChange, _, cx| {
                this.at_desk(cx, |desk, cx| desk.step_change(1, cx))
            }))
            .on_action(cx.listener(|this, _: &PreviousChange, _, cx| {
                this.at_desk(cx, |desk, cx| desk.step_change(-1, cx))
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.quit(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.at_desk(cx, |desk, cx| desk.go(Page::Settings, cx))
            }))
            .on_action(cx.listener(|this, GoTo(nth): &GoTo, _, cx| {
                this.at_desk(cx, |desk, cx| {
                    let Some(nth) = nth.checked_sub(1) else {
                        return desk.go(Page::Inbox, cx);
                    };
                    let project = desk.workbench().projects.get(nth).map(|p| p.id);
                    if let Some(project) = project {
                        desk.pick_project(project, false, cx);
                    }
                })
            }))
            .on_action(
                cx.listener(|this, GiveAnswer(number): &GiveAnswer, window, cx| {
                    if let Ok(parts) = &this.content {
                        parts.give_answer(*number, window, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &NextPart, window, cx| {
                if let Ok(parts) = &this.content {
                    parts.walk(1, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousPart, window, cx| {
                if let Ok(parts) = &this.content {
                    parts.walk(-1, window, cx);
                }
            }))
    }
}

impl MainWindow {
    /// Changes the arrangement of the panes, as long as they are on screen. `change` is told
    /// which one is active.
    fn at_panes(
        &self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Panes<Content>, PaneId, &Room),
    ) {
        self.at_desk(cx, |desk, cx| {
            if desk.page().is_none() {
                desk.arrange(|panes, room| change(panes, panes.active(), room), cx);
            }
        });
    }

    /// Divides the active pane at the first of these sides that has room.
    fn divide(&self, edges: [Edge; 2], cx: &mut Context<Self>) {
        self.at_desk(cx, |desk, cx| {
            if desk.page().is_none() {
                desk.divide(desk.panes().active(), edges, cx);
            }
        });
    }

    fn at_desk(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut Desk, &mut Context<Desk>)) {
        if let Ok(parts) = &self.content {
            parts.desk.update(cx, act);
        }
    }
}
