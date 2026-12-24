//! mia's window: a view of what mia knows, which sends out what the user wants done.

mod column;
pub mod desk;
mod divider;
pub mod entries;
pub mod landing;
mod leaving;
mod news;
mod notices;
mod palette;
mod rail;
mod refusal;
pub(crate) mod search;
mod side;
mod stage;
mod status;
pub mod tell;
mod title_bar;
mod trouble;
mod warning;
mod welcome;
pub mod words;

use std::{path::PathBuf, rc::Rc, sync::Arc};

use gpui_kit::{
    base::FocusTrapElement as _,
    component::{StyledExt as _, TitleBar, WindowExt as _, window_corner_radii},
    prelude::*,
    *,
};
use mia_domain::{ProjectCommand, Trouble, Workbench};

use self::{
    column::Column,
    desk::{Covers, Desk, Frame, Page, Place, Steps, remembered_frame},
    divider::{Divider, GAP},
    side::Side,
    stage::Stage,
};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Host, Measures as _, PLAIN, Surfaces as _,
    TextSize as _, Zoom, height, pt, terminal::FindText, views::Pages,
};

pub use self::{notices::Notices, palette::Goal, warning::Warning};

actions!(
    mia,
    [
        /// Opens the field that finds and does everything.
        Search,
        /// Takes the current session off the stage.
        CloseTab,
        NextTab,
        PreviousTab,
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

/// Goes to the inbox (0) or to the nth bot.
#[derive(Action, Clone, PartialEq)]
#[action(namespace = mia, no_json)]
struct GoTo(usize);

/// Where mia's keys work.
const KEYS: &str = "MainWindow";
/// The same, if mia takes even those that a program in a terminal may want for itself.
const ALL_KEYS: &str = "MainWindow takes_keys";
/// Where those work that belong to the program in a terminal, or to a page.
const KEYS_OUTSIDE_TERMINALS: &str = "MainWindow && !Terminal && !Page";
/// Where those work that belong to the program unless the user wants otherwise.
const SHORT_KEYS: &str = "MainWindow && !Page && (!Terminal || takes_keys)";

/// Below this width in points the side panel covers the stage.
const WIDE: f32 = 1100.;
/// Below this width the column covers it too, when it is asked for.
pub(crate) const MEDIUM: f32 = 860.;

const COLUMN_WIDTHS: divider::Widths = 190. ..=400.;
const SIDE_WIDTHS: divider::Widths = 260. ..=600.;
const STAGE_WIDTH: f32 = 400.;

pub(crate) fn init(cx: &mut App) {
    cx.set_app_identity("mia", "mia");
    crate::conversation::init(cx);
    crate::views::init(cx);
    let outside = Some(KEYS_OUTSIDE_TERMINALS);
    let short = Some(SHORT_KEYS);
    cx.bind_keys([
        KeyBinding::new("ctrl-k", Search, short),
        KeyBinding::new("ctrl-shift-k", Search, Some(KEYS)),
        KeyBinding::new("ctrl-shift-w", CloseTab, Some(KEYS)),
        KeyBinding::new("ctrl-tab", NextTab, Some(KEYS)),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some(KEYS)),
        KeyBinding::new("ctrl-shift-b", ToggleSide, Some(KEYS)),
        KeyBinding::new("ctrl-f", FindText, outside),
        KeyBinding::new("ctrl-shift-f", FindText, outside),
        KeyBinding::new("ctrl-,", OpenSettings, short),
        KeyBinding::new("f6", NextPart, short),
        KeyBinding::new("shift-f6", PreviousPart, short),
        KeyBinding::new("ctrl-f6", NextPart, Some(KEYS)),
        KeyBinding::new("f7", NextChange, outside),
        KeyBinding::new("shift-f7", PreviousChange, outside),
        KeyBinding::new("ctrl-=", Larger, Some(KEYS)),
        KeyBinding::new("ctrl-+", Larger, Some(KEYS)),
        KeyBinding::new("ctrl--", Smaller, Some(KEYS)),
        KeyBinding::new("ctrl-0", UsualSize, Some(KEYS)),
        KeyBinding::new("ctrl-q", Quit, short),
        KeyBinding::new("ctrl-shift-q", Quit, Some(KEYS)),
    ]);
    let places = [
        "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
    ];
    let to_place = |(nth, key)| KeyBinding::new(key, GoTo(nth), short);
    cx.bind_keys(places.into_iter().enumerate().map(to_place));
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
    /// Where the keyboard goes when it enters the rail, the column, the tab row, the stage and the
    /// panel. The tab row is a part of the stage.
    focus: [FocusHandle; 5],
    /// The part that covers the stage. It has the keyboard until it is put away, so that nobody
    /// works with controls they cannot see.
    covering: Option<usize>,
}

const RAIL: usize = 0;
const COLUMN: usize = 1;
const HEAD: usize = 2;
const STAGE: usize = 3;
const SIDE: usize = 4;

impl MainWindow {
    /// Opens mia's window the way it was left. `state` is what mia knows, or why it knows nothing;
    /// whatever changes is shown with [`Self::show`].
    pub fn open(
        state: Result<Arc<Workbench>, Trouble>,
        host: impl Host,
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
            window.set_window_title("mia");
            // The bounds alone say where the window returns to, but do not maximize it.
            if frame.is_some_and(|frame| frame.maximized) && !window.is_maximized() {
                window.zoom_window();
            }
            cx.new(|cx| Self::new(state, host, window, cx))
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

    /// Makes a folder one of the user's projects, and shows them.
    pub fn add_project(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.at_desk(cx, |desk, cx| {
            desk.send(ProjectCommand::Add(folder), cx);
            desk.go(Place::Page(Page::Projects), cx);
        });
    }

    /// Shows what the user has followed a notice for.
    pub fn follow(&self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(desk) = self.desk() {
            palette::pursue(goal, desk, window, cx);
        }
    }

    /// Ends mia. If that cuts something off, the user is asked first.
    pub fn quit(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.desk().cloned() {
            // What is asked is drawn with the window, which has to be free for that.
            Some(desk) => window.defer(cx, move |window, cx| leaving::quit(&desk, window, cx)),
            None => cx.quit(),
        }
    }

    fn desk(&self) -> Option<&Entity<Desk>> {
        Some(&self.content.as_ref().ok()?.desk)
    }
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
        let focus = std::array::from_fn(|_| cx.focus_handle());
        let head = FocusHandle::clone(&focus[HEAD]);
        Self {
            column: cx.new(|cx| Column::new(&desk, cx)),
            stage: cx.new(|cx| Stage::new(&desk, head, cx)),
            side: cx.new(|cx| Side::new(&desk, cx)),
            page: None,
            pages: Pages::default(),
            focus,
            covering: None,
            desk,
        }
    }

    /// Moves the keyboard to the first control of another part.
    fn walk(&self, step: isize, window: &mut Window, cx: &mut App) {
        let here = (self.focus.iter()).position(|part| part.contains_focused(window, cx));
        let count = self.focus.len() as isize;
        let from = here.map_or(if step > 0 { -1 } else { count }, |here| here as isize);
        // Parts that are not on screen now cannot take the keyboard.
        for nth in 1..=count {
            let nth = (from + nth * step).rem_euclid(count) as usize;
            if nth == STAGE && !self.desk.read(cx).is_side_wide() {
                self.desk.update(cx, Desk::put_column_away);
                self.desk.update(cx, Desk::uncover_sessions);
                if self.stage.update(cx, |stage, cx| stage.take_focus(cx)) {
                    return;
                }
            }
            let part = &self.focus[nth];
            window.focus(part, cx);
            window.focus_next(cx);
            if part.contains_focused(window, cx) {
                return;
            }
        }
    }

    /// Puts away what covers the stage, unless the keyboard is somewhere else.
    fn escape(&self, window: &Window, cx: &mut App) {
        if self.desk.read(cx).is_side_wide() {
            if self.focus[SIDE].contains_focused(window, cx) {
                self.desk.update(cx, Desk::toggle_side_width);
            }
            return;
        }
        if self.covering == Some(SIDE) && self.focus[SIDE].contains_focused(window, cx) {
            self.desk.update(cx, Desk::uncover_sessions);
        }
        self.desk.update(cx, Desk::put_column_away);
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

    /// Everything beside the rail.
    fn main(&mut self, window: &mut Window, cx: &mut Context<MainWindow>) -> AnyElement {
        let room = cx.points(window.viewport_size().width);
        let covers = Covers {
            column: room < MEDIUM,
            side: room < WIDE,
        };
        self.desk.update(cx, |desk, cx| desk.set_covers(covers, cx));
        let state = self.desk.read(cx);
        if let Place::Page(page) = state.place() {
            self.cover(None, window, cx);
            return self.page(page, window, cx).into_any_element();
        }
        self.page = None;
        if state.is_new() {
            let welcome = welcome::welcome(&self.desk, cx);
            return self.part(STAGE).w_full().child(welcome).into_any_element();
        }
        if state.is_side_wide() {
            self.cover(Some(SIDE), window, cx);
            let side = self.part(SIDE).w_full().child(self.side.clone());
            return side.into_any_element();
        }
        let covering = match state.current() {
            None => None,
            _ if state.is_column_drawn() => Some(COLUMN),
            _ if covers.side && state.side().is_some() => Some(SIDE),
            _ => None,
        };
        self.cover(covering, window, cx);
        self.sessions(room, covers, cx).into_any_element()
    }

    fn part(&self, nth: usize) -> Div {
        div().h_full().track_focus(&self.focus[nth])
    }

    fn page(&mut self, page: Page, window: &mut Window, cx: &mut App) -> Div {
        let view = match self.page.take() {
            Some((open, view)) if open == page => view,
            _ => self.pages.open(page, &self.desk, window, cx),
        };
        self.page = Some((page, view.clone()));
        self.part(STAGE)
            .w_full()
            .pane(cx)
            .overflow_hidden()
            .child(view)
    }

    /// The column, the open sessions and the side panel, as far as there is room.
    fn sessions(&self, room: f32, covers: Covers, cx: &App) -> Div {
        let l = cx.language();
        let p = cx.palette();
        let state = self.desk.read(cx);
        let column = self.part(COLUMN).pane(cx).overflow_hidden();
        let column = column.child(self.column.clone());
        let main = div().relative().flex().size_full();
        if covers.column && state.current().is_none() {
            return main.child(column.w_full());
        }

        let column_width = state.column_width();
        let stage = self
            .part(STAGE)
            .flex_1()
            .min_w_0()
            .pane(cx)
            .overflow_hidden()
            .child(self.stage.clone());
        let main = main
            .when(!covers.column, |main| {
                let desk = self.desk.clone();
                let edge = Divider {
                    id: "column-edge",
                    name: l.pick("Width of the column", "栏的宽度"),
                    width: column_width,
                    widths: COLUMN_WIDTHS,
                    usual: 256.,
                    before_part: false,
                };
                main.child(column.flex_none().w(pt(column_width)))
                    .child(edge.on_resize(
                        move |width, cx| {
                            desk.update(cx, |desk, cx| desk.set_column_width(width, cx));
                        },
                        cx,
                    ))
            })
            .child(stage);

        let over = |part: usize, view: AnyView| {
            let content = div().size_full().child(view);
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .max_w_full()
                .occlude()
                .floating(cx)
                .bg(p.pane)
                .overflow_hidden()
                .child(content.focus_trap("covering", &self.focus[part]))
        };
        match self.covering {
            Some(COLUMN) => {
                let desk = self.desk.clone();
                let curtain = div()
                    .id("curtain")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(p.ground.alpha(0.6))
                    .on_click(move |_, _, cx| desk.update(cx, Desk::put_column_away));
                let column = over(COLUMN, self.column.clone().into());
                main.child(curtain)
                    .child(column.left_0().w(pt(column_width)))
            }
            Some(_) => {
                let side = over(SIDE, self.side.clone().into());
                main.child(side.right_0().w(pt(state.side_width())))
            }
            None if state.current().is_some() && state.side().is_some() => {
                let desk = self.desk.clone();
                let edge = Divider {
                    id: "side-edge",
                    name: l.pick("Width of the side panel", "侧栏的宽度"),
                    width: state.side_width(),
                    widths: SIDE_WIDTHS,
                    usual: 284.,
                    before_part: true,
                };
                // The stage keeps its room; what is left is for the panel.
                let left = room - rail::WIDTH - column_width - STAGE_WIDTH;
                let width = state.side_width().min(left.max(*SIDE_WIDTHS.start()));
                main.child(edge.on_resize(
                    move |width, cx| desk.update(cx, |desk, cx| desk.set_side_width(width, cx)),
                    cx,
                ))
                .child(
                    self.part(SIDE)
                        .flex_none()
                        .w(pt(width))
                        .pane(cx)
                        .overflow_hidden()
                        .child(self.side.clone()),
                )
            }
            None => main,
        }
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
                        .children(title_bar::debugged(&*self.host, cx)),
                )
                .child(div().flex_1().min_h_0().child(trouble::trouble(
                    trouble,
                    self.host.clone(),
                    cx,
                ))),
            Ok(parts) => {
                let title_bar = title_bar::title_bar(&parts.desk, window, cx).into_any_element();
                let rail = rail::rail(&parts.desk, cx).into_any_element();
                let main = parts.main(window, cx);
                let warning = warning::warning(&parts.desk, cx);
                let refusal = refusal::refusal(&parts.desk, cx);
                let content = div()
                    .relative()
                    .v_flex()
                    .size_full()
                    .child(title_bar)
                    .children(warning)
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .child(parts.part(RAIL).flex_none().child(rail))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .pr(GAP)
                                    .pb(GAP)
                                    .child(main),
                            ),
                    );
                content.children(refusal)
            }
        };
        let desk = self.content.as_ref().ok().map(|parts| parts.desk.read(cx));
        let keys = match desk.is_some_and(Desk::takes_keys) {
            true => ALL_KEYS,
            false => KEYS,
        };
        content
            .id("window")
            .key_context(keys)
            .track_focus(&self.focus)
            .rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_bl(corners.bottom_left)
            .rounded_br(corners.bottom_right)
            .bg(p.ground)
            .text_color(p.ink)
            .list()
            .font_weight(PLAIN)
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
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| {
                this.at_desk(cx, |desk, cx| {
                    if let Some(session) = desk.current().map(|session| session.id) {
                        desk.close(session, cx);
                    }
                })
            }))
            .on_action(
                cx.listener(|this, _: &NextTab, _, cx| {
                    this.at_desk(cx, |desk, cx| desk.turn(1, cx))
                }),
            )
            .on_action(cx.listener(|this, _: &PreviousTab, _, cx| {
                this.at_desk(cx, |desk, cx| desk.turn(-1, cx))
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
                this.at_desk(cx, |_, cx| cx.emit(Steps(1)))
            }))
            .on_action(cx.listener(|this, _: &PreviousChange, _, cx| {
                this.at_desk(cx, |_, cx| cx.emit(Steps(-1)))
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.quit(window, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| {
                this.at_desk(cx, |desk, cx| desk.go(Place::Page(Page::Settings), cx))
            }))
            .on_action(cx.listener(|this, GoTo(nth): &GoTo, _, cx| {
                this.at_desk(cx, |desk, cx| {
                    let bots = &desk.workbench().bots;
                    let bot = |nth: usize| bots.get(nth).map(|bot| Place::Bot(bot.id));
                    let place = match nth.checked_sub(1) {
                        None => Some(Place::Inbox),
                        Some(nth) => bot(nth),
                    };
                    if let Some(place) = place {
                        desk.go(place, cx);
                    }
                })
            }))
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
    fn at_desk(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut Desk, &mut Context<Desk>)) {
        if let Ok(parts) = &self.content {
            parts.desk.update(cx, act);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{
        AppContext as _, Context, FocusHandle, InteractiveElement as _, IntoElement,
        ParentElement as _, Render, TestAppContext, Window, div, test::TestWindowExt as _,
    };

    use super::{ALL_KEYS, KEYS, NextPart, Rc, Search};

    /// A window with nothing but a place for a program in it.
    struct Shell {
        keys: &'static str,
        terminal: FocusHandle,
        heard: Rc<RefCell<Vec<String>>>,
    }

    impl Render for Shell {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (window, program) = (self.heard.clone(), self.heard.clone());
            let next = self.heard.clone();
            div()
                .key_context(self.keys)
                .on_action(move |_: &Search, _, _| window.borrow_mut().push("search".into()))
                .on_action(move |_: &NextPart, _, _| next.borrow_mut().push("next part".into()))
                .child(
                    div()
                        .key_context("Terminal")
                        .track_focus(&self.terminal)
                        .on_key_down(move |event, _, _| {
                            program.borrow_mut().push(event.keystroke.key.clone())
                        }),
                )
        }
    }

    /// Presses keys while a program in a terminal has the keyboard, and tells who heard them.
    fn press(keys: &'static str, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(crate::init);
        let heard = Rc::<RefCell<Vec<String>>>::default();
        let window = cx.add_window(|window, cx| {
            let terminal = cx.focus_handle();
            window.focus(&terminal, cx);
            Shell {
                keys,
                terminal,
                heard: heard.clone(),
            }
        });
        for key in [
            "ctrl-k",
            "ctrl-f",
            "f6",
            "escape",
            "ctrl-shift-k",
            "ctrl-f6",
        ] {
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.press(key, cx);
            })
            .unwrap();
        }
        heard.take()
    }

    #[gpui_kit::test]
    async fn a_program_in_a_terminal_gets_all_keys_but_those_with_a_way_around(
        cx: &mut TestAppContext,
    ) {
        let heard = press(KEYS, cx);
        assert_eq!(heard, ["k", "f", "f6", "escape", "search", "next part"]);
    }

    #[gpui_kit::test]
    async fn the_user_can_have_the_short_keys_work_in_a_terminal(cx: &mut TestAppContext) {
        let heard = press(ALL_KEYS, cx);
        let expected = ["search", "f", "next part", "escape", "search", "next part"];
        assert_eq!(heard, expected);
    }
}
