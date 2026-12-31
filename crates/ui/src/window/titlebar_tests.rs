//! Hit-test regressions for title-bar drag regions, header controls, and window buttons.

use std::{
    cell::Cell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Decorations, Entity, HitboxBehavior,
    HitboxId, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement as _, Pixels, PlatformInput, Point, Render, Role, ScrollDelta, ScrollEvent,
    Styled as _, Task, TestAppContext, Tiling, VisualTestContext, WeakEntity, Window, WindowBounds,
    WindowDecorations, WindowOptions, canvas,
    component::{TitleBar, button::Button},
    div, point, px, size,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use jiff::Timestamp;
use mia_browser::{DownloadError, NoBrowser, Program, Refusal, Size as BrowserSize};
use mia_domain::{
    AgentChoice, AgentId, AgentSettings, Automation, AutomationId, Bot, BotFile, ChangedFile,
    ClientEnvironments, Command, CommitId, EnvironmentTarget, Installation, Loss, ModelSpec,
    Obstacle, PageId, PermissionMode, Picture, PictureId, Plan, Planner, Portrait, Profile,
    Project, Refused, RemoteLine, Role as SessionRole, Run, RunIn, Schedule, Secret, Selection,
    Session, SessionId, Space, Wake, Workbench, Written,
};
use mia_models::{Draft, Helper};
use serde_json::json;
use uuid::Uuid;

use super::{
    MainWindow,
    desk::{Covers, Desk, Page, Panel, Spot},
    frame::moves_window,
    pane::Content,
    side::Side,
};
use crate::{
    Browser, BrowserView, Closeup, Host, Language, TellFetched, TellReview, Web, choose_language,
    height,
};

struct Nowhere;

impl Browser for Nowhere {
    fn watch(&self, _: WeakEntity<Web>, _: &mut App) -> Task<()> {
        Task::ready(())
    }

    fn pages(&self, _: SessionId) -> Vec<mia_browser::Page> {
        Vec::new()
    }

    fn open(&self, _: SessionId, _: Option<&str>, _: &mut App) -> Task<Result<PageId, Refusal>> {
        Task::ready(Err(Refusal::BrowserEnded))
    }

    fn close(&self, _: PageId) {}

    fn hand_back(&self, _: PageId) {}

    fn view(
        &self,
        _: PageId,
        _: BrowserSize,
        _: WeakEntity<Web>,
        _: &mut App,
    ) -> Option<Box<dyn BrowserView>> {
        None
    }

    fn find(&self, _: &mut App) -> Task<Option<Result<Program, NoBrowser>>> {
        Task::ready(None)
    }

    fn download(&self, _: TellFetched, _: &mut App) -> Task<()> {
        Task::ready(())
    }

    fn check(&self, _: &mut App) -> Task<Result<Option<String>, DownloadError>> {
        Task::ready(Ok(None))
    }
}

#[derive(Clone)]
struct StubHost {
    remote: Option<RemoteLine>,
}

impl Default for StubHost {
    fn default() -> Self {
        Self {
            remote: Some(RemoteLine {
                device_id: Uuid::from_u128(900).into(),
                service_name: "studio.example".into(),
                address: "198.51.100.10:7443".into(),
            }),
        }
    }
}

impl Host for StubHost {
    fn send(&self, _: Command, _: &mut App) -> Task<Result<(), Refused>> {
        Task::ready(Ok(()))
    }

    fn quit(&self, _: &mut App) {}

    fn watch(&self, _: SessionId, _: WeakEntity<Closeup>, _: &mut App) -> Task<()> {
        Task::ready(())
    }

    fn follow_review(&self, _: SessionId, _: TellReview, _: &mut App) -> Task<()> {
        Task::ready(())
    }

    fn compare(&self, _: SessionId, _: &ChangedFile, _: &mut App) -> Task<Result<String, Refused>> {
        Task::ready(Ok(String::new()))
    }

    fn loss(&self, _: SessionId, _: &mut App) -> Task<Result<Loss, Refused>> {
        Task::ready(Err(Refused::OutOfReach))
    }

    fn draft_about_changes(
        &self,
        _: SessionId,
        _: Helper,
        _: &mut App,
    ) -> Task<Result<Draft, Refused>> {
        Task::ready(Err(Refused::OutOfReach))
    }

    fn folder(&self) -> &Path {
        Path::new("/tmp/mia-titlebar-test")
    }

    fn keep_picture(
        &self,
        _: SessionId,
        _: PictureId,
        _: Picture,
        _: &mut App,
    ) -> Task<Result<PathBuf, Refused>> {
        Task::ready(Err(Refused::OutOfReach))
    }

    fn picture(
        &self,
        _: Option<SessionId>,
        _: PictureId,
        _: &mut App,
    ) -> Task<Result<Picture, Refused>> {
        Task::ready(Err(Refused::OutOfReach))
    }

    fn environments(&self) -> ClientEnvironments {
        ClientEnvironments {
            active: EnvironmentTarget::Local,
            remotes: self.remote.clone().into_iter().collect(),
        }
    }

    fn starts_at_login(&self) -> Option<bool> {
        Some(false)
    }

    fn start_at_login(&self, _: bool) -> Result<(), Refused> {
        Ok(())
    }

    fn agents(&self, _: &AgentSettings) -> Vec<Profile> {
        Vec::new()
    }

    fn find(&self, _: &AgentId, _: &mut App) -> Task<Result<Installation, Obstacle>> {
        Task::ready(Err(Obstacle::NotInstalled("stub".into())))
    }

    fn models(&self, _: &AgentId, _: &mut App) -> Task<Result<Vec<ModelSpec>, Refused>> {
        Task::ready(Ok(Vec::new()))
    }

    fn store_variable(
        &self,
        _: &AgentId,
        _: &str,
        _: Secret,
        _: &mut App,
    ) -> Task<Result<(), Refused>> {
        Task::ready(Ok(()))
    }

    fn delete_variable(&self, _: &AgentId, _: &str, _: &mut App) -> Task<Result<(), Refused>> {
        Task::ready(Ok(()))
    }

    fn runs(&self, _: AutomationId, _: u32, _: &mut App) -> Task<Result<Vec<Run>, Refused>> {
        Task::ready(Ok(Vec::new()))
    }

    fn files(&self, _: Space, _: &mut App) -> Task<Result<BTreeMap<BotFile, Written>, Refused>> {
        Task::ready(Ok(BTreeMap::new()))
    }

    fn browser(&self) -> Rc<dyn Browser> {
        Rc::new(Nowhere)
    }
}

fn id<T: From<Uuid>>(n: u128) -> T {
    Uuid::from_u128(n).into()
}

fn sample_workbench() -> Workbench {
    let project = Project {
        id: id(1),
        name: "shop-web".into(),
        path: "/srv/shop-web".into(),
        trusted: true,
        lasting_logins: false,
        leftovers: Vec::new(),
    };
    let bot = Bot {
        id: id(2),
        name: "Celia".into(),
        position: "Engineer".into(),
        job: String::new(),
        portrait: Portrait::for_new_bot(None, &[]),
        agent: AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection::default(),
        },
        mode: None,
        permission: PermissionMode::Ask,
        paused: false,
        paused_in: Default::default(),
        browser: true,
        template: None,
    };
    let space = Space {
        bot: bot.id,
        project: Some(project.id),
    };
    let mut session = Session::new(
        id(10),
        SessionRole::Home(space),
        bot.agent.clone(),
        Timestamp::UNIX_EPOCH,
    );
    session.project = Some(project.id);
    session.worktree = Some(mia_domain::Worktree {
        repository: "/srv/shop-web/.git".into(),
        path: "/srv/shop-web/.worktrees/t1".into(),
        folder: "/srv/shop-web/.worktrees/t1".into(),
        branch: "feat/check".into(),
        start: CommitId("abc1234".into()),
        target: Some("main".into()),
        left_out: 0,
    });
    let hourly = Plan {
        name: "Reviews".into(),
        wake: Wake::At {
            schedule: Schedule::Every { minutes: 60 },
            grace: Default::default(),
        },
        instructions: "Look at the open pull requests.".into(),
        run_in: RunIn::Home,
        precheck: None,
    };
    let reviews = Automation::new(id(20), space, hourly, Planner::User, Timestamp::UNIX_EPOCH);
    let mut workbench = Workbench {
        automations: vec![reviews],
        projects: vec![project],
        bots: vec![bot],
        sessions: vec![session],
        ..Workbench::default()
    };
    workbench
        .settings
        .insert("window".into(), json!({ "language": "English" }));
    workbench
}

/// Paints a normal hitbox behind `inner` so tests can observe whether a point reaches the
/// `moves_window` drag layer (`window.mouse_hit_test.ids`) or is occluded by a control in front.
struct Probed<V: Render> {
    backdrop: Rc<Cell<Option<HitboxId>>>,
    inner: Entity<V>,
}

impl<V: Render> Render for Probed<V> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let backdrop = self.backdrop.clone();
        div()
            .relative()
            .size_full()
            .child(
                canvas(
                    move |bounds, window, _| {
                        backdrop.set(Some(
                            window.insert_hitbox(bounds, HitboxBehavior::Normal).id,
                        ));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(self.inner.clone())
    }
}

struct Harness<'a> {
    cx: &'a mut TestAppContext,
    handle: AnyWindowHandle,
    main: Entity<MainWindow>,
    backdrop: Rc<Cell<Option<HitboxId>>>,
}

impl<'a> Harness<'a> {
    async fn open(workbench: Workbench, host: StubHost, cx: &'a mut TestAppContext) -> Self {
        let backdrop = Rc::new(Cell::new(None));
        let backdrop_view = backdrop.clone();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1400.), px(900.)),
            ))),
            window_decorations: Some(WindowDecorations::Client),
            ..TitleBar::window_options()
        };
        let opening = cx.update(|cx| {
            crate::init(cx);
            choose_language(Some(Language::EN), cx);
            gpui_kit::open_window(options, cx, move |window, cx| {
                let main = cx.new(|cx| MainWindow::new(Ok(Arc::new(workbench)), host, window, cx));
                cx.new(|_| Probed {
                    backdrop: backdrop_view,
                    inner: main,
                })
            })
        });
        let (_, probed) = opening.await.expect("window opens");
        let handle = *cx.windows().last().expect("window is open");
        let main = probed.read_with(cx, |probed, _| probed.inner.clone());
        cx.simulate_window_decorations_change(
            handle,
            Decorations::Client {
                tiling: Tiling::default(),
            },
        );
        cx.run_until_parked();
        Self {
            cx,
            handle,
            main,
            backdrop,
        }
    }

    fn desk(&self) -> Entity<Desk> {
        self.main
            .read_with(self.cx, |main, _| main.desk().cloned())
            .expect("desk exists")
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.cx
            .simulate_window_resize(self.handle, size(px(width), px(height)));
        self.cx.run_until_parked();
    }

    fn render(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(300));
        self.cx.run_until_parked();
        self.cx
            .update_window(self.handle, |_, window, cx| {
                window.render_frame(cx);
            })
            .expect("window is open");
    }

    fn see<R>(&mut self, look: impl FnOnce(&mut Window) -> R) -> R {
        self.render();
        self.cx
            .update_window(self.handle, |_, window, _| look(window))
            .expect("window is open")
    }

    fn find_label(&mut self, label: &str) -> ElementSnapshot {
        self.see(|window| {
            let matches = window.find_all_by_label(label);
            matches
                .iter()
                .find(|it| !matches!(it.role(), Some(Role::Label | Role::Heading | Role::Group)))
                .cloned()
                .unwrap_or_else(|| window.find_by_label(label))
        })
    }

    /// True if hit-testing `at` reaches `moves_window`'s drag hitbox behind the header controls.
    fn hits_drag_layer(&mut self, at: Point<Pixels>) -> bool {
        self.render();
        let mut visual = VisualTestContext::from_window(self.handle, self.cx);
        visual.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.run_until_parked();
        let backdrop = self.backdrop.clone();
        self.cx
            .update_window(self.handle, |_, window, _| {
                backdrop
                    .get()
                    .expect("backdrop hitbox painted")
                    .should_handle_scroll(window)
            })
            .expect("window is open")
    }

    fn assert_window_buttons_occlude_drag(&mut self, context: &str) {
        let (controls_bounds, inner_bar_bounds) = self.see(|window| {
            let controls = window.find("window-controls");
            let controls_path = controls.path();
            let title_bars = window.find_all("title-bar");
            let inner = title_bars
                .into_iter()
                .filter(|bar| controls_path.starts_with(bar.path()))
                .max_by_key(|bar| bar.path().len())
                .expect("window-controls lives inside a title-bar");
            (controls.bounds(), inner.bounds())
        });
        assert_eq!(
            inner_bar_bounds.size.width, controls_bounds.size.width,
            "{context}: window_buttons internal drag bar must stay zero-width"
        );
        for button_id in ["minimize", "maximize", "close"] {
            let center = self.see(|window| {
                window
                    .within("window-controls")
                    .find(button_id)
                    .bounds()
                    .center()
            });
            assert!(
                !self.hits_drag_layer(center),
                "{context}: window button `{button_id}` at {center:?} must occlude outer Drag"
            );
        }
    }
}

#[gpui_kit::test]
async fn moves_window_stops_propagation_when_child_prevents_default_but_keeps_empty_drag(
    cx: &mut TestAppContext,
) {
    struct PlainBar;

    impl Render for PlainBar {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let content = div()
                .flex()
                .items_center()
                .size_full()
                .child(Button::new("plain-btn").label("Tap").on_click(|_, _, _| {}))
                .child(div().flex_1());
            div()
                .size_full()
                .child(moves_window(content, height::HEADER))
        }
    }

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(600.), px(200.)),
        ))),
        window_decorations: Some(WindowDecorations::Client),
        ..TitleBar::window_options()
    };
    let opening = cx.update(|cx| {
        crate::init(cx);
        gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| PlainBar))
    });
    let _ = opening.await.expect("window opens");
    let handle = *cx.windows().last().expect("window is open");
    cx.run_until_parked();

    let (btn_center, empty_spacer) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let btn = window.find("plain-btn").bounds();
            let bar = window.find("title-bar").bounds();
            (btn.center(), point(bar.right() - px(40.), bar.center().y))
        })
        .expect("window is open");

    let on_button = cx
        .update_window(handle, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: btn_center,
                    pressed_button: None,
                    modifiers: Modifiers::none(),
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: btn_center,
                    modifiers: Modifiers::none(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            )
        })
        .expect("window is open");
    assert!(
        !on_button.propagate,
        "component button inside moves_window must stop MouseDown propagation"
    );

    let on_empty = cx
        .update_window(handle, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: empty_spacer,
                    pressed_button: None,
                    modifiers: Modifiers::none(),
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: empty_spacer,
                    modifiers: Modifiers::none(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            )
        })
        .expect("window is open");
    assert!(
        on_empty.propagate,
        "empty drag area in moves_window must let MouseDown propagate for native caption drag"
    );
}

#[gpui_kit::test]
async fn header_controls_and_window_buttons_occlude_drag_while_empty_space_remains_draggable(
    cx: &mut TestAppContext,
) {
    let mut h = Harness::open(sample_workbench(), StubHost::default(), cx).await;
    let desk = h.desk();

    // 1. Column::head — Mia back-to-sessions and Fold buttons occlude Drag; middle spacer drags.
    let mia_btn = h.find_label("Back to the sessions").bounds();
    let fold_btn = h.find_label("Fold the side column away").bounds();
    let col_spacer = point((mia_btn.right() + fold_btn.left()) / 2., mia_btn.center().y);
    assert!(!h.hits_drag_layer(mia_btn.center()), "Column::head Mia");
    assert!(!h.hits_drag_layer(fold_btn.center()), "Column::head fold");
    assert!(
        h.hits_drag_layer(col_spacer),
        "Column::head empty spacer must remain draggable"
    );

    // 2. Column::back + Settings wide mode — Back button, search box, Page::actions, Page::back,
    // and window_buttons occlude Drag; empty header space drags and Settings body still scrolls.
    desk.update(h.cx, |desk, cx| {
        desk.open_settings(Spot::Templates, cx);
    });
    let leave_btn = h.find_label("Leave the settings").bounds();
    let col_bounds = h.see(|window| window.find("column").bounds());
    let back_spacer = point(col_bounds.right() - px(16.), leave_btn.center().y);
    assert!(
        !h.hits_drag_layer(leave_btn.center()),
        "Column::back Leave settings"
    );
    assert!(
        h.hits_drag_layer(back_spacer),
        "Column::back empty space must remain draggable"
    );

    let search = h.find_label("Search the settings").bounds();
    let new_tpl = h.find_label("New template").bounds();
    let add_duty = h.find_label("Add a duty").bounds();
    let reset_all = h.find_label("Reset all to default").bounds();
    let settings_spacer = point(col_bounds.right() + px(80.), search.center().y);
    assert!(!h.hits_drag_layer(search.center()), "Settings search box");
    assert!(
        !h.hits_drag_layer(new_tpl.center()),
        "Settings Page::actions New template"
    );
    assert!(
        !h.hits_drag_layer(add_duty.center()),
        "Settings Page::actions Add a duty"
    );
    assert!(
        !h.hits_drag_layer(reset_all.center()),
        "Settings Page::actions Reset all"
    );
    h.assert_window_buttons_occlude_drag("Settings wide");
    assert!(
        h.hits_drag_layer(settings_spacer),
        "Settings wide header spacer must remain draggable"
    );

    // Vertical scroll inside Settings body remains unobstructed.
    h.resize(1400., 560.);
    let first_card_before = h.see(|window| window.find("template-tech-lead").bounds().top());
    let scroll_point = point(px(700.), px(360.));
    {
        let mut visual = VisualTestContext::from_window(h.handle, h.cx);
        visual.simulate_event(ScrollEvent {
            position: scroll_point,
            delta: ScrollDelta::Pixels(point(px(0.), px(-240.))),
            ..Default::default()
        });
    }
    h.cx.run_until_parked();
    let first_card_after = h.see(|window| window.find("template-tech-lead").bounds().top());
    assert!(
        first_card_after < first_card_before,
        "Settings vertical scroll must work ({first_card_before:?} -> {first_card_after:?})"
    );
    h.resize(1400., 900.);

    // Settings sub-page Page::back button also occludes Drag behind it.
    desk.update(h.cx, |desk, cx| {
        desk.open_settings(Spot::NewTemplate, cx);
    });
    let subpage_back = h.find_label("Back to Bot templates").bounds();
    assert!(
        !h.hits_drag_layer(subpage_back.center()),
        "Settings sub-page Page::back"
    );

    // 3. Settings folded/narrow top bar — column_button, environment switcher, tabs, window_buttons
    // occlude Drag; trailing empty space on a wide folded window drags; wheel scroll over tabs works.
    desk.update(h.cx, |desk, cx| {
        desk.open_settings(Spot::Look, cx);
        desk.toggle_column(cx);
    });
    h.resize(1900., 900.);
    let side_col_btn = h.find_label("Side column").bounds();
    let env_btn = h.find_label("This computer").bounds();
    let look_tab = h.find_label("Look and language").bounds();
    let browser_tab = h.find_label("Browser").bounds();
    let narrow_top_spacer = point(browser_tab.right() + px(80.), look_tab.center().y);
    assert!(
        !h.hits_drag_layer(side_col_btn.center()),
        "Settings top Side column"
    );
    assert!(
        !h.hits_drag_layer(env_btn.center()),
        "Settings top environment switcher"
    );
    assert!(
        !h.hits_drag_layer(look_tab.center()),
        "Settings top Look tab"
    );
    assert!(
        !h.hits_drag_layer(browser_tab.center()),
        "Settings top Browser tab"
    );
    h.assert_window_buttons_occlude_drag("Settings folded top");
    assert!(
        h.hits_drag_layer(narrow_top_spacer),
        "Settings folded top empty trailing space must remain draggable"
    );

    // Horizontal wheel scroll directly over a Settings tab still scrolls parts_in_a_row.
    desk.update(h.cx, |desk, cx| {
        desk.open_settings(Spot::Devices, cx);
    });
    h.resize(620., 700.);
    let tab_bounds = h.see(|window| {
        window
            .within("settings")
            .find_by_label("Other computers")
            .bounds()
    });
    assert!(
        !h.hits_drag_layer(tab_bounds.center()),
        "Settings narrow tab must occlude Drag"
    );
    {
        let mut visual = VisualTestContext::from_window(h.handle, h.cx);
        visual.simulate_event(ScrollEvent {
            position: tab_bounds.center(),
            delta: ScrollDelta::Pixels(point(px(-60.), px(0.))),
            ..Default::default()
        });
    }
    h.cx.run_until_parked();
    let tab_after_scroll = h.see(|window| {
        window
            .within("settings")
            .find_by_label("Other computers")
            .bounds()
    });
    assert!(
        tab_after_scroll.left() < tab_bounds.left(),
        "parts_in_a_row horizontal scroll must work over tabs ({:?} -> {:?})",
        tab_bounds.left(),
        tab_after_scroll.left()
    );

    // 4. PageHeader (Automations with folded column) — column_button, env switcher, Back to the
    // sessions, page action button, and window_buttons occlude Drag; empty spacer drags.
    h.resize(1400., 900.);
    desk.update(h.cx, |desk, cx| desk.go(Page::Automations, cx));
    let side_col_btn = h.find_label("Side column").bounds();
    let env_btn = h.find_label("This computer").bounds();
    let back_to_sessions = h.find_label("Back to the sessions").bounds();
    let new_auto = h.find_label("New automation").bounds();
    let page_spacer = point(new_auto.left() - px(80.), new_auto.center().y);
    assert!(
        !h.hits_drag_layer(side_col_btn.center()),
        "PageHeader Side column"
    );
    assert!(
        !h.hits_drag_layer(env_btn.center()),
        "PageHeader environment switcher"
    );
    assert!(
        !h.hits_drag_layer(back_to_sessions.center()),
        "PageHeader Back to the sessions"
    );
    assert!(
        !h.hits_drag_layer(new_auto.center()),
        "PageHeader action button"
    );
    h.assert_window_buttons_occlude_drag("PageHeader");
    assert!(
        h.hits_drag_layer(page_spacer),
        "PageHeader empty spacer must remain draggable"
    );

    // 5. Single-pane Stage + pane::header — session header controls + window_buttons occlude Drag;
    // title area remains draggable.
    desk.update(h.cx, |desk, cx| {
        desk.open(id::<SessionId>(10), cx);
        if desk.side().is_some() {
            desk.toggle_side(cx);
        }
    });
    let side_col_btn = h.find_label("Side column").bounds();
    let env_btn = h.find_label("This computer").bounds();
    let chat_tab = h.find_label("Chat").bounds();
    let terminal_tab = h.find_label("Terminal").bounds();
    let actions_btn = h.find_label("Session actions").bounds();
    let side_panel_btn = h.find_label("Side panel").bounds();
    let divide_btn = h.find_label("Divide. With Shift: downwards").bounds();
    let pane_spacer = point(
        (env_btn.right() + chat_tab.left()) / 2.,
        chat_tab.center().y,
    );
    assert!(
        !h.hits_drag_layer(side_col_btn.center()),
        "Single pane Side column"
    );
    assert!(
        !h.hits_drag_layer(env_btn.center()),
        "Single pane environment switcher"
    );
    assert!(
        !h.hits_drag_layer(chat_tab.center()),
        "Single pane Chat tab"
    );
    assert!(
        !h.hits_drag_layer(terminal_tab.center()),
        "Single pane Terminal tab"
    );
    assert!(
        !h.hits_drag_layer(actions_btn.center()),
        "Single pane session actions"
    );
    assert!(
        !h.hits_drag_layer(side_panel_btn.center()),
        "Single pane side panel button"
    );
    assert!(
        !h.hits_drag_layer(divide_btn.center()),
        "Single pane divide"
    );
    h.assert_window_buttons_occlude_drag("Single pane session header");
    assert!(
        h.hits_drag_layer(pane_spacer),
        "Single pane title area must remain draggable"
    );

    // 6. Side::header (docked) — panel tabs + window_buttons occlude Drag; empty spacer drags.
    desk.update(h.cx, |desk, cx| desk.open_side(Panel::Items, cx));
    let items_tab = h.find_label("Items").bounds();
    let changes_tab = h.find_label("Changes").bounds();
    let files_tab = h.find_label("Files").bounds();
    let browser_tab = h.find_label("Browser").bounds();
    let min_btn = h.see(|window| window.within("window-controls").find("minimize").bounds());
    assert!(!h.hits_drag_layer(items_tab.center()), "Side Items tab");
    assert!(!h.hits_drag_layer(changes_tab.center()), "Side Changes tab");
    assert!(!h.hits_drag_layer(files_tab.center()), "Side Files tab");
    assert!(!h.hits_drag_layer(browser_tab.center()), "Side Browser tab");
    h.assert_window_buttons_occlude_drag("Side::header");
    if min_btn.left() - browser_tab.right() > px(8.) {
        let side_spacer = point(
            (browser_tab.right() + min_btn.left()) / 2.,
            items_tab.center().y,
        );
        assert!(
            h.hits_drag_layer(side_spacer),
            "Side::header empty space between tabs and window buttons must remain draggable"
        );
    }

    // 7. Single-pane Project Room header — room_actions (Bot templates, Changes) occlude Drag.
    desk.update(h.cx, |desk, cx| {
        desk.toggle_side(cx);
        desk.open(Content::Room { project: id(1) }, cx);
    });
    let room_templates = h.find_label("Bot templates").bounds();
    let room_changes = h.find_label("Changes").bounds();
    assert!(
        !h.hits_drag_layer(room_templates.center()),
        "Room header Bot templates"
    );
    assert!(
        !h.hits_drag_layer(room_changes.center()),
        "Room header Changes"
    );
    h.assert_window_buttons_occlude_drag("Single pane Room header");
}

#[gpui_kit::test]
async fn covering_side_header_close_button_and_tabs_occlude_drag(cx: &mut TestAppContext) {
    let backdrop = Rc::new(Cell::new(None));
    let backdrop_view = backdrop.clone();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(420.), px(700.)),
        ))),
        window_decorations: Some(WindowDecorations::Client),
        ..TitleBar::window_options()
    };
    let opening = cx.update(|cx| {
        crate::init(cx);
        choose_language(Some(Language::EN), cx);
        gpui_kit::open_window(options, cx, move |_, cx| {
            let host: Rc<dyn Host> = Rc::new(StubHost::default());
            let desk = cx.new(|cx| Desk::new(Arc::new(sample_workbench()), host, cx));
            desk.update(cx, |desk, cx| {
                desk.set_covers(
                    Covers {
                        column: false,
                        side: true,
                    },
                    cx,
                );
                desk.open(id::<SessionId>(10), cx);
                desk.open_side(Panel::Items, cx);
            });
            let side = cx.new(|cx| Side::new(&desk, cx));
            cx.new(|_| Probed {
                backdrop: backdrop_view,
                inner: side,
            })
        })
    });
    let _ = opening.await.expect("window opens");
    let handle = *cx.windows().last().expect("window is open");
    cx.run_until_parked();

    let (items_tab, close_side, spacer) = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let items = window.find_by_label("Items").bounds();
            let browser = window.find_by_label("Browser").bounds();
            let close = window.find_by_label("Close the side panel").bounds();
            let spacer = point((browser.right() + close.left()) / 2., items.center().y);
            (items.center(), close.center(), spacer)
        })
        .expect("window is open");

    let hits = |pt: Point<Pixels>, cx: &mut TestAppContext| {
        let mut visual = VisualTestContext::from_window(handle, cx);
        visual.simulate_mouse_move(pt, None, Modifiers::none());
        cx.run_until_parked();
        cx.update_window(handle, |_, window, _| {
            backdrop
                .get()
                .expect("backdrop painted")
                .should_handle_scroll(window)
        })
        .expect("window is open")
    };

    assert!(!hits(items_tab, cx), "covering Side Items tab");
    assert!(!hits(close_side, cx), "covering Side close-side button");
    assert!(
        hits(spacer, cx),
        "covering Side empty header spacer must remain draggable"
    );
}
