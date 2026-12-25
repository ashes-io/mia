//! Someone who uses mia's window, finding everything by the names that a screen reader reads out.
#![allow(dead_code, reason = "each test program uses a part of this")]

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, LayoutStats, Modifiers, MouseButton, Pixels, Point,
    Role, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px, size,
    test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _},
};
use mia_domain::{Command, Picture, PictureId, Trouble, Workbench};
use mia_ui::*;
use serde_json::{Value, json};

use crate::sample::Backstage;

/// Far more than anything takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

/// mia's window, and someone who uses it.
pub struct User<'a> {
    pub cx: &'a mut TestAppContext,
    pub window: Entity<MainWindow>,
    pub handle: AnyWindowHandle,
    /// What mia has shown last.
    shown: Workbench,
    pub backstage: Backstage,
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
        Self::with(Ok(Arc::new(workbench)), Backstage::default(), cx).await
    }

    pub async fn with(
        state: std::result::Result<Arc<Workbench>, Trouble>,
        backstage: Backstage,
        cx: &'a mut TestAppContext,
    ) -> Self {
        let shown = state.as_deref().cloned().unwrap_or_default();
        let had_panes = (shown.settings.get("window")).is_some_and(|it| it.get("panes").is_some());
        let opening = cx.update(|cx| {
            mia_ui::init(cx);
            choose_language(Some(Language::English), cx);
            MainWindow::open(state, backstage.clone(), None, cx)
        });
        let window = opening.await.expect("the window opens");
        let handle = *cx.windows().last().expect("the window is open");
        let mut user = Self {
            cx,
            window,
            handle,
            shown,
            backstage,
        };
        user.cx.run_until_parked();
        // mia opens with what waits for the user, if anything does. Whoever had sessions open goes
        // on to them.
        if had_panes {
            let go_on = |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                if window.try_find("stage").is_none() {
                    window.click("back-to-sessions", cx);
                }
            };
            user.act(go_on);
        }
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

    /// Looks at the last frame as mia drew it by itself, without forcing a fresh draw.
    pub fn as_drawn<R>(&mut self, look: impl FnOnce(&mut gpui_kit::Window) -> R) -> R {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.handle, |_, window, _| look(window))
            .expect("the window is open")
    }

    /// The control that goes by this name.
    pub fn find(&mut self, name: &str) -> ElementSnapshot {
        self.see(|window| {
            control(window.find_all_by_label(name)).unwrap_or_else(|| window.find_by_label(name))
        })
    }

    pub fn sees(&mut self, name: &str) -> bool {
        self.see(|window| {
            let found = window.find_all_by_label(name);
            found.iter().any(|it| it.visible())
        })
    }

    /// What a screen reader adds to this name, such as what a dialog says below its question.
    pub fn hears_about(&mut self, name: &str) -> Option<String> {
        self.see(|window| {
            let found = window.find_all_by_label(name);
            found
                .iter()
                .find_map(|it| it.description().map(str::to_owned))
        })
    }

    /// What was built and laid out since this was asked last.
    pub fn drawn(&mut self) -> LayoutStats {
        let drawn = self.cx.update_window(self.handle, |_, window, _| {
            let drawn = window.layout_stats();
            window.reset_layout_stats();
            drawn
        });
        drawn.expect("the window is open")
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

    /// Searches for something and goes to what is found first.
    pub fn open(&mut self, what: &str) {
        self.press("ctrl-k");
        self.type_in(what);
        self.press("enter");
    }

    pub fn click(&mut self, name: &str) {
        self.click_with(MouseButton::Left, name);
    }

    /// Presses the control of this name in one part of the window.
    pub fn click_in(&mut self, part: &'static str, name: &str) {
        let place = self.place_in(part, name);
        self.click_at(MouseButton::Left, place);
    }

    /// Takes the entry of this name in the menu that is open.
    pub fn choose(&mut self, name: &str) {
        let place = self.see(|window| {
            let entries = window.find_all_by_role(Role::MenuItem);
            let entry = entries.iter().find(|it| it.label() == Some(name));
            entry.map(|entry| entry.bounds().center())
        });
        let place = place.unwrap_or_else(|| panic!("the menu has no {name}"));
        self.click_at(MouseButton::Left, place);
    }

    /// The middle of the control of this name in one part of the window.
    pub fn place_in(&mut self, part: &'static str, name: &str) -> Point<Pixels> {
        self.see(|window| {
            let part = window.within(part);
            let target = control(part.find_all_by_label(name));
            let target = target.unwrap_or_else(|| part.find_by_label(name));
            assert!(target.visible(), "{name} is out of sight");
            target.bounds().center()
        })
    }

    pub fn click_with(&mut self, button: MouseButton, name: &str) {
        let target = self.find(name);
        assert!(target.visible(), "{name} is out of sight");
        self.click_at(button, target.bounds().center());
    }

    /// Clicks on something while a key such as `Ctrl` is held.
    pub fn click_holding(&mut self, modifiers: Modifiers, name: &str) {
        let place = self.find(name).bounds().center();
        self.click_at_holding(modifiers, place);
    }

    pub fn click_at_holding(&mut self, modifiers: Modifiers, place: Point<Pixels>) {
        let mut cx = VisualTestContext::from_window(self.handle, self.cx);
        cx.simulate_mouse_move(place, None, modifiers);
        cx.simulate_click(place, modifiers);
        self.cx.run_until_parked();
    }

    pub fn click_at(&mut self, button: MouseButton, place: Point<Pixels>) {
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

    /// Takes hold of something and moves it over a place without letting go.
    pub fn hold(&mut self, from: Point<Pixels>, over: Point<Pixels>) {
        let (left, none) = (MouseButton::Left, Modifiers::none());
        let mut cx = VisualTestContext::from_window(self.handle, self.cx);
        cx.simulate_mouse_move(from, None, none);
        cx.simulate_mouse_down(from, left, none);
        for step in [0.1, 0.5, 1.] {
            cx.simulate_mouse_move(from + (over - from) * step, left, none);
        }
    }

    pub fn drop_at(&mut self, place: Point<Pixels>) {
        let mut cx = VisualTestContext::from_window(self.handle, self.cx);
        cx.simulate_mouse_up(place, MouseButton::Left, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Turns the wheel over a place. More than zero scrolls back.
    pub fn turn_wheel(&mut self, place: Point<Pixels>, by: f32) {
        let mut cx = VisualTestContext::from_window(self.handle, self.cx);
        cx.simulate_event(ScrollEvent {
            position: place,
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            ..Default::default()
        });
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

    /// mia has something to say about itself.
    pub fn warn(&mut self, warning: Warning) {
        self.window
            .update(self.cx, |window, cx| window.warn(warning, cx));
        self.cx.run_until_parked();
    }

    /// The service of mia is gone, or back.
    pub fn miss_service(&mut self, away: Option<Away>) {
        self.window
            .update(self.cx, |window, cx| window.miss_service(away, cx));
        self.cx.run_until_parked();
    }

    /// mia has news.
    pub fn show(&mut self, state: std::result::Result<Workbench, Trouble>) {
        if let Ok(workbench) = &state {
            self.shown.clone_from(workbench);
        }
        self.window
            .update(self.cx, |window, cx| window.show(state.map(Arc::new), cx));
        self.cx.run_until_parked();
    }

    /// What mia knows, as far as it has told the window.
    pub fn workbench(&self) -> Workbench {
        self.shown.clone()
    }

    /// What was last kept under this name in the settings, if anything was.
    pub fn kept(&self, setting: &str) -> Option<Value> {
        let sent = self.backstage.sent.borrow();
        sent.iter().rev().find_map(|command| match command {
            Command::Set { name, value } if name == setting => Some(value.clone()),
            _ => None,
        })
    }

    /// What the user has asked mia to do, apart from what the window keeps by itself.
    pub fn asked(&self) -> Vec<Command> {
        let sent = self.backstage.sent.borrow();
        let keeps = |it: &&Command| matches!(it, Command::Set { .. } | Command::KeepPicture { .. });
        sent.iter().filter(|it| !keeps(it)).cloned().collect()
    }

    /// The pictures that mia keeps, in the order in which they came.
    pub fn kept_pictures(&self) -> Vec<(PictureId, Picture)> {
        self.backstage.pictures.borrow().clone()
    }
}

/// The one control among the elements of a name. That of a group may be the name of one of its
/// controls, too.
fn control(named: Vec<ElementSnapshot>) -> Option<ElementSnapshot> {
    let is_text =
        |it: &ElementSnapshot| matches!(it.role(), Some(Role::Label | Role::Heading | Role::Group));
    let (texts, controls): (Vec<_>, Vec<_>) = named.into_iter().partition(is_text);
    let group = texts.into_iter().find(|it| it.role() == Some(Role::Group));
    match <[_; 1]>::try_from(controls) {
        Ok([control]) => Some(control),
        Err(controls) => group.filter(|_| controls.is_empty()),
    }
}
