//! When mia has to end because the system or the user's session does.
//!
//! The service has no window that a desktop could close, and it outlives the display on purpose.
//! So it looks for itself whether the session is still there.

#[cfg(unix)]
mod unix {
    use std::{io, process, sync::mpsc, thread, time::Duration};

    use signal_hook::{
        consts::{SIGHUP, SIGINT, SIGTERM},
        iterator::Signals,
    };
    use zbus::{
        blocking::{Connection, MessageIterator, Proxy, proxy},
        proxy::CacheProperties,
        zvariant::OwnedObjectPath,
    };

    /// How long everything may take that has to end with mia. It is more than the engine gives its
    /// agents.
    const LIMIT: Duration = Duration::from_secs(15);

    /// How often to look for the end of a login. The system does not announce it.
    const PAUSE: Duration = Duration::from_secs(5);

    /// Calls `end` once, when the system, the end of the desktop or a terminal wants mia to end. mia
    /// need not follow: after the limit it ends in any case.
    pub fn watch(end: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let mut signals = Signals::new([SIGTERM, SIGINT, SIGHUP])?;
        let (tell, told) = mpsc::channel();
        let watch = |name: &str, ends: Box<dyn FnOnce() -> Option<()> + Send>| {
            let tell = tell.clone();
            let look = move || {
                if ends().is_some() {
                    let _ = tell.send(());
                }
            };
            thread::Builder::new().name(name.into()).spawn(look)
        };
        watch(
            "signals",
            Box::new(move || signals.forever().next().map(drop)),
        )?;
        watch("session bus", Box::new(bus_ends))?;
        watch("login", Box::new(login_ends))?;
        let ending = move || {
            if told.recv().is_ok() {
                end();
                thread::sleep(LIMIT);
                process::exit(1);
            }
        };
        thread::Builder::new().name("ending".into()).spawn(ending)?;
        Ok(())
    }

    /// Returns when the bus of the desktop is gone, which ends with the user's session. `None` if
    /// there is none.
    fn bus_ends() -> Option<()> {
        let bus = Connection::session().ok()?;
        MessageIterator::from(bus).for_each(drop);
        Some(())
    }

    /// Returns when the user has left their desktop. `None` if the system does not know.
    fn login_ends() -> Option<()> {
        let bus = Connection::system().ok()?;
        let user = login(&bus, "/org/freedesktop/login1/user/self", "User").ok()?;
        let (_, desktop): (String, OwnedObjectPath) = user.get_property("Display").ok()?;
        let desktop = login(&bus, desktop.as_str(), "Session").ok()?;
        let state = || desktop.get_property::<String>("State");
        // Whoever runs without a desktop has none to outlive.
        state().ok()?;
        loop {
            thread::sleep(PAUSE);
            match state() {
                // It stays like that for as long as a program of the session runs, such as mia.
                Ok(state) if state == "closing" => return Some(()),
                Ok(_) => {}
                // The session is not there any more.
                Err(zbus::Error::MethodError(..)) => return Some(()),
                Err(_) => return None,
            }
        }
    }

    fn login<'a>(bus: &Connection, path: &'a str, kind: &str) -> zbus::Result<Proxy<'a>> {
        proxy::Builder::new(bus)
            .destination("org.freedesktop.login1")?
            .path(path)?
            .interface(format!("org.freedesktop.login1.{kind}"))?
            .cache_properties(CacheProperties::No)
            .build()
    }
}

#[cfg(unix)]
pub use unix::watch;

#[cfg(windows)]
pub fn watch(_end: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    Ok(())
}
