//! mia calls the user back when a bot has a question, and a click on the notice leads there.

use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
};

use mia_store::{Change, Store};
use mock_api::{Answer, MockApi};
use serde_json::json;
use zbus::{
    blocking::{Connection, connection::Builder},
    zvariant::OwnedValue,
};

use crate::{desktop::*, work::Work};

const NOTIFICATIONS: &str = "/org/freedesktop/Notifications";

/// The part of a desktop that shows notices.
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

struct Notices {
    bus: Connection,
    shown: Receiver<(String, String)>,
}

impl Notices {
    fn on(desktop: &Desktop) -> Self {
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
    fn sees_one(&self) -> (String, String) {
        self.shown.recv_timeout(PATIENCE).expect("a notice")
    }

    /// Clicks on the notice until mia hears it, which begins once it knows its number.
    #[track_caller]
    fn click(&self, desktop: &Desktop, what_comes: &str, has_come: impl Fn(&Desktop) -> bool) {
        desktop.wait_until(what_comes, |desktop| {
            let click = self.bus.emit_signal(
                None::<&str>,
                NOTIFICATIONS,
                "org.freedesktop.Notifications",
                "ActionInvoked",
                &(1_u32, "default"),
            );
            click.unwrap();
            has_come(desktop)
        });
    }
}

#[test]
fn a_new_bot_calls_the_user_back_whether_mia_has_a_window_or_not() {
    let mut desktop = Desktop::new();
    let notices = Notices::on(&desktop);
    let mock = MockApi::start();
    for (name, value) in Work::environment(&mock) {
        desktop.set(name, &value);
    }
    for (question, until) in [
        ("Ship it today?", "elsewhere"),
        ("And tell them?", "closed"),
    ] {
        let input = json!({"question": question, "answers": ["Go ahead"]});
        let ask = Answer::new().hold(until);
        mock.agent.push(ask.call("mcp__mia__ask_user", input));
        mock.agent.push(Answer::new().text("I have asked you."));
    }
    mock.agent.push(Answer::new().text("Then I ship it."));
    let knows = json!({ "knows_mia_goes_on": true });
    let (mut store, _) = Store::open(&desktop.data()).unwrap();
    store.save(&[Change::Setting("window", &knows)]).unwrap();
    drop(store);
    let hears = |question: &str| {
        let requests = mock.agent.requests();
        let mut requests = requests.iter();
        requests.any(|it| it.mentions(&format!("> {question}")) && it.mentions("Go ahead"))
    };
    // The question is in the side panel, below its tabs, its cross and the way to all items.
    let answer = ["F6", "Tab", "Tab", "Tab", "Return"];

    let (_mia, window) = desktop.open();
    desktop.keys(&["ctrl+k"]);
    desktop.types("New bot");
    desktop.keys(&["Return"]);
    desktop.types("Ada");
    desktop.keys(&["Return", "ctrl+k"]);
    desktop.types("Ada, prepare the release");
    desktop.keys(&["Return"]);
    mock.agent.wait_for(1);

    desktop.open_another();
    mock.release("elsewhere");
    let about = "Ada  ·  #1 Ship it today?";
    assert_eq!(notices.sees_one(), ("Ship it today?".into(), about.into()));
    notices.click(&desktop, "mia in front", |desktop| {
        desktop.is_in_front(&window)
    });
    desktop.keys(&answer);
    desktop.wait_until("the first answer", |_| hears("Ship it today?"));

    desktop.close(&window);
    mock.release("closed");
    let about = "Ada  ·  #2 And tell them?";
    assert_eq!(notices.sees_one(), ("And tell them?".into(), about.into()));
    notices.click(&desktop, "a window in front", |desktop| {
        let windows = desktop.windows();
        windows.first().is_some_and(|it| desktop.is_in_front(it))
    });
    desktop.keys(&answer);
    desktop.wait_until("the second answer", |_| hears("And tell them?"));
}
