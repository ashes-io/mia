//! The part of a desktop that shows notices.

use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use zbus::{
    blocking::{Connection, connection::Builder},
    zvariant::OwnedValue,
};

use crate::desktop::{Desktop, MOMENT, PATIENCE};

const NOTIFICATIONS: &str = "/org/freedesktop/Notifications";

struct Shade(Sender<(String, String)>);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Shade {
    fn get_capabilities(&self) -> Vec<&str> {
        vec!["actions", "body", "body-markup"]
    }

    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("shade", "mia", "1", "1.2")
    }

    #[expect(clippy::too_many_arguments, reason = "this is what programs send")]
    fn notify(
        &self,
        _program: &str,
        _replaces: u32,
        _icon: &str,
        title: String,
        body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _timeout: i32,
    ) -> u32 {
        self.0.send((title, body)).unwrap();
        1
    }

    fn close_notification(&self, _id: u32) {}
}

/// All that the desktop shows from now on.
pub struct Notices {
    bus: Connection,
    shown: Receiver<(String, String)>,
}

impl Notices {
    pub fn on(desktop: &Desktop) -> Self {
        let (seen, shown) = mpsc::channel();
        let bus = Builder::address(desktop.bus())
            .and_then(|bus| bus.name("org.freedesktop.Notifications"))
            .and_then(|bus| bus.serve_at(NOTIFICATIONS, Shade(seen)))
            .and_then(Builder::build);
        Self {
            bus: bus.unwrap(),
            shown,
        }
    }

    /// The title and the text of the next notice.
    #[track_caller]
    pub fn sees_one(&self) -> (String, String) {
        self.shown.recv_timeout(PATIENCE).expect("a notice")
    }

    /// Clicks on the notice until mia hears it, which begins once it knows its number.
    #[track_caller]
    pub fn click(&self, desktop: &Desktop, what_comes: &str, has_come: impl Fn(&Desktop) -> bool) {
        desktop.wait_until(what_comes, |desktop| {
            let click = self.bus.emit_signal(
                None::<&str>,
                NOTIFICATIONS,
                "org.freedesktop.Notifications",
                "ActionInvoked",
                &(1_u32, "default"),
            );
            click.unwrap();
            thread::sleep(MOMENT);
            has_come(desktop)
        });
    }
}
