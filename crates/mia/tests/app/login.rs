//! The part of the system that knows who is logged in.

use std::{
    process::Child,
    sync::{Arc, Mutex},
};

use zbus::{
    blocking::{Connection, connection::Builder},
    zvariant::OwnedObjectPath,
};

use crate::desktop::{Desktop, bus, kill};

const SESSION: &str = "/org/freedesktop/login1/session/_31";

struct User;

#[zbus::interface(name = "org.freedesktop.login1.User")]
impl User {
    /// The session in which the user has their desktop.
    #[zbus(property)]
    fn display(&self) -> (String, OwnedObjectPath) {
        ("1".into(), SESSION.try_into().unwrap())
    }
}

struct Session(Arc<Mutex<&'static str>>);

#[zbus::interface(name = "org.freedesktop.login1.Session")]
impl Session {
    #[zbus(property)]
    fn state(&self) -> String {
        (*self.0.lock().unwrap()).into()
    }
}

pub struct Login {
    daemon: Child,
    state: Arc<Mutex<&'static str>>,
    _bus: Connection,
}

impl Login {
    /// The user has logged in to this desktop.
    pub fn on(desktop: &mut Desktop) -> Self {
        let (daemon, address) = bus();
        desktop.set("DBUS_SYSTEM_BUS_ADDRESS", &address);
        let state = Arc::new(Mutex::new("active"));
        let bus = Builder::address(address.as_str())
            .and_then(|bus| bus.name("org.freedesktop.login1"))
            .and_then(|bus| bus.serve_at("/org/freedesktop/login1/user/self", User))
            .and_then(|bus| bus.serve_at(SESSION, Session(state.clone())))
            .and_then(Builder::build);
        Self {
            daemon,
            state,
            _bus: bus.unwrap(),
        }
    }

    /// The user logs out, while programs of theirs still run.
    pub fn ends(&self) {
        *self.state.lock().unwrap() = "closing";
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        kill(&mut self.daemon);
    }
}
