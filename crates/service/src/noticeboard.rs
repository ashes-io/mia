//! The part of the desktop that shows notices, and tells when the user clicks on one.

#[cfg(unix)]
mod unix {
    use std::{
        collections::HashMap,
        io,
        sync::{
            Arc, Mutex, MutexGuard, PoisonError,
            mpsc::{self, Sender},
        },
        thread,
    };

    use mia_domain::Matter;
    use zbus::{
        blocking::{Connection, Proxy},
        zvariant::Value,
    };

    use crate::Notice;

    /// Shows notices for as long as mia runs.
    pub struct Noticeboard(Sender<Notice>);

    /// Where the notices lead that were shown, by the numbers that the desktop has given them.
    type Shown = Arc<Mutex<HashMap<u32, Option<Matter>>>>;

    impl Noticeboard {
        /// `hear` is told where the notice leads that the user has clicked on, with the token that
        /// lets a window come to the front.
        pub fn new(
            hear: impl Fn(Option<Matter>, Option<String>) + Send + Sync + 'static,
        ) -> io::Result<Self> {
            let (sender, notices) = mpsc::channel::<Notice>();
            let hear = Arc::new(hear);
            let show = move || {
                let mut reached = None;
                for notice in notices {
                    // There may be one only later.
                    if reached.is_none() {
                        reached = reach(hear.clone()).ok();
                    }
                    let Some((desktop, shown)) = &reached else {
                        continue;
                    };
                    let mut shown = lock(shown);
                    if let Ok(number) = post(desktop, &notice) {
                        shown.insert(number, notice.about);
                    }
                }
            };
            // The desktop may take its time, and the service does not wait for it.
            thread::Builder::new().name("notices".into()).spawn(show)?;
            Ok(Self(sender))
        }

        pub fn show(&self, notice: Notice) {
            let _ = self.0.send(notice);
        }
    }

    /// Shows a notice that leads nowhere. Fails if the desktop has no place for it.
    pub fn show_notice(title: &str, body: &str) -> zbus::Result<()> {
        let notice = Notice {
            title: title.into(),
            body: body.into(),
            about: None,
        };
        post(&desktop()?, &notice).map(drop)
    }

    fn desktop() -> zbus::Result<Proxy<'static>> {
        Proxy::new(
            &Connection::session()?,
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
        )
    }

    fn post(desktop: &Proxy, notice: &Notice) -> zbus::Result<u32> {
        // The desktop takes this for markup, and agents write in it.
        let body = notice.body.replace('&', "&amp;").replace('<', "&lt;");
        let click = vec!["default", "mia"];
        let hints = HashMap::from([("desktop-entry", Value::from("mia"))]);
        // It replaces no other one, and stays as long as is usual there.
        let words = (
            "Mia",
            0_u32,
            "mia",
            &notice.title,
            body,
            click,
            hints,
            -1_i32,
        );
        desktop.call("Notify", &words)
    }

    /// Finds the desktop, and has a thread wait for clicks there.
    fn reach(
        hear: Arc<impl Fn(Option<Matter>, Option<String>) + Send + Sync + 'static>,
    ) -> zbus::Result<(Proxy<'static>, Shown)> {
        let desktop = desktop()?;
        let shown = Shown::default();
        let (known, signals) = (shown.clone(), desktop.receive_all_signals()?);
        let listen = move || {
            let mut token = None;
            for signal in signals {
                let Ok((number, word)) = signal.body().deserialize::<(u32, String)>() else {
                    continue;
                };
                match signal.header().member().map(|member| member.as_str()) {
                    // It comes just before the click for which it is meant.
                    Some("ActivationToken") => token = Some((number, word)),
                    Some("ActionInvoked") => {
                        let token = token.take().filter(|(it, _)| *it == number);
                        // Every program hears of every click.
                        if let Some(about) = lock(&known).get(&number) {
                            hear(*about, token.map(|(_, token)| token));
                        }
                    }
                    _ => {}
                }
            }
        };
        thread::Builder::new().name("clicks".into()).spawn(listen)?;
        Ok((desktop, shown))
    }

    fn lock(shown: &Shown) -> MutexGuard<'_, HashMap<u32, Option<Matter>>> {
        shown.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(windows)]
mod windows {
    use std::io;

    use mia_domain::Matter;

    use crate::Notice;

    pub struct Noticeboard;

    impl Noticeboard {
        pub fn new(
            _hear: impl Fn(Option<Matter>, Option<String>) + Send + Sync + 'static,
        ) -> io::Result<Self> {
            Ok(Self)
        }

        pub fn show(&self, _notice: Notice) {}
    }

    pub fn show_notice(_title: &str, _body: &str) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(unix)]
pub use unix::{Noticeboard, show_notice};
#[cfg(windows)]
pub use windows::{Noticeboard, show_notice};
