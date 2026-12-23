//! Someone who uses mia's window, finding everything by the names that a screen reader reads out.
#![allow(dead_code, reason = "each test program uses a part of this")]

use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, Modifiers, MouseButton, Pixels, Point, Role,
    TestAppContext, VisualTestContext, px, size,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::{Command, Workbench};
use mia_ui::*;
use serde_json::{Value, json};

/// Far more than anything takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

/// mia's window, and someone who uses it.
pub struct User<'a> {
    pub cx: &'a mut TestAppContext,
    pub window: Entity<MainWindow>,
    pub handle: AnyWindowHandle,
    pub sent: Rc<RefCell<Vec<Command>>>,
}

impl<'a> User<'a> {
    /// Someone who speaks English and opens the window for the first time.
    pub async fn of(workbench: Workbench, cx: &'a mut TestAppContext) -> Self {
        Self::who_remembers(json!({ "language": "English" }), workbench, cx).await
    }

    /// `memory` is what the window has kept in the settings.
    pub async fn who_remembers(
        memory: Value,
        mut workbench: Workbench,
        cx: &'a mut TestAppContext,
    ) -> Self {
        workbench.settings.insert("window".into(), memory);
        Self::with(Ok(Arc::new(workbench)), cx).await
    }

    pub async fn with(
        state: std::result::Result<Arc<Workbench>, Trouble>,
        cx: &'a mut TestAppContext,
    ) -> Self {
        let sent = Rc::<RefCell<Vec<Command>>>::default();
        let opening = cx.update(|cx| {
            mia_ui::init(cx);
            choose_language(Some(Language::English), cx);
            let sent = sent.clone();
            let send = move |command, _: &mut _| sent.borrow_mut().push(command);
            MainWindow::open(state, send, cx)
        });
        let window = opening.await.expect("the window opens");
        let handle = *cx.windows().last().expect("the window is open");
        let user = Self {
            cx,
            window,
            handle,
            sent,
        };
        user.cx.run_until_parked();
        user
    }

    /// Looks once every movement has come to its end.
    pub fn see<R>(&mut self, look: impl FnOnce(&mut gpui_kit::Window) -> R) -> R {
        self.cx.executor().advance_clock(Duration::from_millis(300));
        self.cx.run_until_parked();
        let seen = self.cx.update_window(self.handle, |_, window, cx| {
            window.render_frame(cx);
            look(window)
        });
        seen.expect("the window is open")
    }

    /// The control that goes by this name.
    pub fn find(&mut self, name: &str) -> ElementSnapshot {
        self.see(|window| {
            let is_text = |it: &ElementSnapshot| {
                matches!(it.role(), Some(Role::Label | Role::Heading | Role::Group))
            };
            // The name of a group of controls may be that of one of them.
            let mut controls = window.find_all_by_label(name);
            controls.retain(|it| !is_text(it));
            match &controls[..] {
                [control] => control.clone(),
                _ => window.find_by_label(name),
            }
        })
    }

    pub fn sees(&mut self, name: &str) -> bool {
        self.see(|window| {
            let found = window.find_all_by_label(name);
            found.iter().any(|it| it.visible())
        })
    }

    /// Lets the user think for a second.
    pub fn pause(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.cx.run_until_parked();
    }

    /// Waits for something that happens on another thread.
    pub fn wait(&mut self, mut until: impl FnMut(&mut Self) -> bool) {
        let begun = Instant::now();
        while !until(self) {
            let waited = begun.elapsed();
            assert!(waited < PATIENCE, "gave up; there is {}", self.everything());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn wait_to_see(&mut self, name: &str) {
        self.wait(|user| user.sees(name));
    }

    /// All that a screen reader could find.
    pub fn everything(&mut self) -> String {
        self.see(|window| format!("{:#?}", window.elements()))
    }

    /// The names of all controls of a kind, from top to bottom.
    pub fn names(&mut self, role: Role) -> Vec<String> {
        self.see(|window| {
            let found = window.find_all_by_role(role);
            let names = found.iter().filter_map(|it| it.label());
            names.map(str::to_owned).collect()
        })
    }

    pub fn click(&mut self, name: &str) {
        self.click_with(MouseButton::Left, name);
    }

    pub fn click_with(&mut self, button: MouseButton, name: &str) {
        let target = self.find(name);
        assert!(target.visible(), "{name} is out of sight");
        let place = target.bounds().center();
        let mut cx = VisualTestContext::from_window(self.handle, self.cx);
        cx.simulate_mouse_move(place, None, Modifiers::none());
        cx.simulate_mouse_down(place, button, Modifiers::none());
        cx.simulate_mouse_up(place, button, Modifiers::none());
        self.cx.run_until_parked();
    }

    pub fn point_at(&mut self, place: Point<Pixels>) {
        let mut cx = VisualTestContext::from_window(self.handle, self.cx);
        cx.simulate_mouse_move(place, None, Modifiers::none());
    }

    pub fn press(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.act(|window, cx| window.press(key, cx));
        }
    }

    pub fn type_in(&mut self, text: &str) {
        self.act(|window, cx| window.input(text, cx));
    }

    /// Puts this text into a field, in place of what is there.
    pub fn fill(&mut self, field: &str, text: &str) {
        self.click(field);
        self.press("ctrl-a");
        match text {
            "" => self.press("backspace"),
            _ => self.type_in(text),
        }
    }

    pub fn act(&mut self, act: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App)) {
        let done = self.cx.update_window(self.handle, |_, window, cx| {
            window.render_frame(cx);
            act(window, cx);
        });
        done.expect("the window is open");
        self.cx.run_until_parked();
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.cx
            .simulate_window_resize(self.handle, size(px(width), px(height)));
        self.cx.run_until_parked();
    }

    /// mia has news.
    pub fn show(&mut self, state: std::result::Result<Workbench, Trouble>) {
        self.window
            .update(self.cx, |window, cx| window.show(state.map(Arc::new), cx));
        self.cx.run_until_parked();
    }

    /// What was last kept under this name in the settings, if anything was.
    pub fn kept(&self, setting: &str) -> Option<Value> {
        let sent = self.sent.borrow();
        sent.iter().rev().find_map(|command| match command {
            Command::Set { name, value } if name == setting => Some(value.clone()),
            _ => None,
        })
    }

    /// What the user has asked mia to do, apart from what the window keeps for itself.
    pub fn asked(&self) -> Vec<Command> {
        let sent = self.sent.borrow();
        let own = |command: &&Command| !matches!(command, Command::Set { .. });
        sent.iter().filter(own).cloned().collect()
    }
}
