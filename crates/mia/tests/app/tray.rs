//! mia's icon in the tray, seen by a desktop that has one.

use std::sync::mpsc::{self, Receiver, Sender};

use zbus::{
    blocking::{Connection, Proxy, connection::Builder, fdo::DBusProxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

use crate::{desktop::*, work::Work};

/// The part of a desktop that programs tell of their icons.
struct Watcher(Sender<String>);

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String) {
        self.0.send(service).unwrap();
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
}

struct Tray {
    bus: Connection,
    icons: Receiver<String>,
}

/// An entry of a menu: its id, its properties and the entries below it.
type Entry = (
    i32,
    std::collections::HashMap<String, OwnedValue>,
    Vec<OwnedValue>,
);

impl Tray {
    fn on(desktop: &Desktop) -> Self {
        let (seen, icons) = mpsc::channel();
        let bus = Builder::address(desktop.bus())
            .and_then(|bus| bus.name("org.kde.StatusNotifierWatcher"))
            .and_then(|bus| bus.serve_at("/StatusNotifierWatcher", Watcher(seen)))
            .and_then(Builder::build);
        Self {
            bus: bus.unwrap(),
            icons,
        }
    }

    fn sees_icon(&self) -> Proxy<'_> {
        let name = self.icons.recv_timeout(PATIENCE).unwrap();
        Proxy::new(
            &self.bus,
            name,
            "/StatusNotifierItem",
            "org.kde.StatusNotifierItem",
        )
        .unwrap()
    }

    fn has(&self, icon: &Proxy) -> bool {
        let bus = DBusProxy::new(&self.bus).unwrap();
        bus.name_has_owner(icon.destination().clone()).unwrap()
    }

    /// Chooses the entry of this name in the menu of an icon.
    fn choose(&self, icon: &Proxy, name: &str) {
        let menu: OwnedObjectPath = icon.get_property("Menu").unwrap();
        let service = icon.destination().to_owned();
        let menu = Proxy::new(&self.bus, service, menu, "com.canonical.dbusmenu").unwrap();
        let everything = (0, -1, Vec::<&str>::new());
        let (_, (_, _, entries)): (u32, Entry) = menu.call("GetLayout", &everything).unwrap();
        let entries = entries
            .into_iter()
            .map(|entry| Entry::try_from(entry).unwrap());
        let has_name = |(_, properties, _): &Entry| {
            let label = properties.get("label").cloned();
            label.is_some_and(|label| String::try_from(label).unwrap() == name)
        };
        let (id, ..) = entries.into_iter().find(has_name).expect(name);
        let _: () = menu
            .call("Event", &(id, "clicked", Value::from(0), 0_u32))
            .unwrap();
    }
}

#[test]
fn an_icon_in_the_tray_stands_for_the_closed_window() {
    let desktop = Desktop::new();
    let tray = Tray::on(&desktop);
    let work = Work::on(&desktop);
    let (_mia, window) = desktop.open();
    let service = desktop.sees_service();
    work.begins();
    assert!(
        tray.icons.try_recv().is_err(),
        "it needs no icon with a window"
    );
    desktop.close(&window);

    let icon = tray.sees_icon();
    assert_eq!(icon.get_property::<String>("Title").unwrap(), "Mia");
    let _: () = icon.call("Activate", &(0, 0)).unwrap();
    let window = desktop.sees_window();
    desktop.wait_until("the icon to go", |_| !tray.has(&icon));

    desktop.close(&window);
    let icon = tray.sees_icon();
    tray.choose(&icon, "Quit Mia");
    // An agent is at work, so the window asks first.
    desktop.sees_window();
    assert!(service.is_running());
}
