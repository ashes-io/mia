//! From the start of mia to its end. The window comes and goes; mia goes on without it for as long
//! as there is something to do.

use std::{cell::RefCell, fmt::Display, io, rc::Rc, thread, time::Duration};

use async_channel::{Receiver, Sender};
use gpui_kit::{
    App, AsyncApp, Entity, GraphicalEnvironment, QuitMode, SharedString, Window, WindowingRequest,
};
use jiff::Timestamp;
use mia_ui::{Assets, MainWindow, Warning};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM},
    iterator::Signals,
};

use crate::{
    Places,
    complaint::Complaint,
    crash,
    debug::Door,
    instance::{Call, Desktop, Instance, Visit, Wish},
    startup,
    tray::Tray,
    window::{Behind, Mia},
};

/// What happens to mia from outside its window, one thing after the other.
pub enum Happening {
    /// Someone has started mia again.
    Visit(Visit),
    /// Someone has used the icon in the tray.
    Tray(Wish, Desktop),
    /// Someone has clicked on the notice with this tag.
    Notice(SharedString),
    WindowClosed,
}

/// How long everything may take that has to end with mia, once it is told to end. It is more than
/// the engine gives its agents.
const LIMIT: Duration = Duration::from_secs(15);

/// Runs mia until the user, the system or the end of the desktop ends it. If there is one that
/// runs, that does what is wanted instead. With `debug`, other programs of the user can look into
/// this one.
///
/// `silent` is the user's login shell, if that has not told its environment.
pub fn run(
    places: Places,
    debug: bool,
    call: Call,
    silent: Option<String>,
) -> Result<(), Complaint> {
    let (happens, happenings) = async_channel::unbounded();
    let visits = happens.clone();
    let hear = move |visit| {
        // Whoever comes when mia is about to end is sent away and tries again.
        let _ = visits.try_send(Happening::Visit(visit));
    };
    let Some(_instance) = Instance::claim(&places.run, &call, hear)? else {
        return Ok(());
    };
    let told_to_end = signals()?;
    let door = debug.then(|| Door::open(&places)).transpose()?;
    let report = crash::left_behind(&places.data).map(Warning::Crashed);
    crash::watch(&places.data);
    let warnings = report.into_iter().chain(silent.map(Warning::SilentShell));

    let mia = Rc::new(Mia::new(places, debug));
    let outcome = Rc::new(RefCell::new(Ok(())));
    let life = Life {
        mia: mia.clone(),
        happens,
    };
    let (coming, first) = (happenings.clone(), outcome.clone());
    gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::Explicit)
        // Unlike a connection that is made at the start, one that is asked for may fail.
        .with_windowing(WindowingRequest::Headless)
        .run(move |cx| {
            mia_ui::init(cx);
            if let Some(door) = door {
                door.serve(life.mia.clone(), cx);
            }
            cx.spawn(async move |cx| {
                if told_to_end.recv().await.is_ok() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            let closed = life.happens.clone();
            cx.on_window_closed(move |_, _| {
                let _ = closed.try_send(Happening::WindowClosed);
            })
            .detach();
            let clicked = life.happens.clone();
            cx.on_system_notification_response(move |response, _| {
                let _ = clicked.try_send(Happening::Notice(response.tag));
            });
            cx.spawn(
                async move |cx| match life.answer(call.wish, call.desktop, cx).await {
                    Ok(()) => {
                        life.warn(warnings, cx);
                        life.go_on(coming, cx).await
                    }
                    Err(complaint) => {
                        *first.borrow_mut() = Err(complaint);
                        cx.update(|cx| cx.quit());
                    }
                },
            )
            .detach();
        });
    happenings.close();
    // Ending the agents can take longer than an application has while it closes.
    mia.engine.take();
    outcome.replace(Ok(()))
}

/// Hears when the system, the end of the desktop or a terminal wants mia to end. The signals are
/// not for mia alone to follow: after the limit it ends in any case.
fn signals() -> io::Result<Receiver<()>> {
    let mut signals = Signals::new([SIGTERM, SIGINT, SIGHUP])?;
    let (tell, told) = async_channel::bounded(1);
    thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            if signals.forever().next().is_some() {
                let _ = tell.try_send(());
                thread::sleep(LIMIT);
                std::process::exit(1);
            }
        })?;
    Ok(told)
}

struct Life {
    mia: Rc<Mia>,
    happens: Sender<Happening>,
}

impl Life {
    async fn go_on(&self, happenings: Receiver<Happening>, cx: &mut AsyncApp) {
        while let Ok(happening) = happenings.recv().await {
            match happening {
                Happening::Visit(visit) => {
                    let Call { wish, desktop } = visit.call.clone();
                    let answer = self.answer(wish, desktop, cx).await;
                    visit.answer(answer.map_err(|complaint| complaint.to_string()));
                }
                Happening::Tray(wish, desktop) => {
                    if let Err(complaint) = self.answer(wish, desktop, cx).await {
                        complaint.tell();
                    }
                }
                Happening::Notice(tag) => {
                    if let Err(complaint) = self.follow(&tag, cx).await {
                        complaint.tell();
                    }
                }
                Happening::WindowClosed => self.step_back(cx).await,
            }
        }
    }

    /// Tells the user something about mia itself, in the window that has just opened.
    fn warn(&self, warnings: impl Iterator<Item = Warning>, cx: &mut AsyncApp) {
        let window = self.mia.window.borrow().clone();
        for warning in warnings {
            let _ = window
                .as_ref()
                .map(|window| window.update(cx, |window, cx| window.warn(warning, cx)));
        }
    }

    /// Does what someone outside the window wants.
    async fn answer(
        &self,
        wish: Wish,
        desktop: Desktop,
        cx: &mut AsyncApp,
    ) -> Result<(), Complaint> {
        if wish == Wish::Quit && self.is_nothing_at_work() {
            cx.update(|cx| cx.quit());
            return Ok(());
        }
        let content = self.show_window(desktop, cx).await?;
        match wish {
            Wish::Show { folder: None } => {}
            Wish::Show {
                folder: Some(folder),
            } => content.update(cx, |content, cx| content.add_project(folder, cx)),
            Wish::Quit => with_window(&content, cx, |window, cx| {
                content.update(cx, |content, cx| content.quit(window, cx));
            }),
        }
        Ok(())
    }

    /// Brings the window to the front with what a notice is about.
    async fn follow(&self, tag: &str, cx: &mut AsyncApp) -> Result<(), Complaint> {
        let notices = self.mia.notices.borrow().clone();
        let goal = notices.and_then(|it| it.read_with(cx, |it, _| it.goal(tag).cloned()));
        let environment = cx.update(|cx| cx.graphical_environment());
        let (Some(goal), Some(environment)) = (goal, environment) else {
            return Ok(());
        };
        let desktop = Desktop {
            environment: GraphicalEnvironment {
                activation_token: None,
                ..environment
            },
            startup_id: None,
        };
        let content = self.show_window(desktop, cx).await?;
        with_window(&content, cx, |window, cx| {
            content.update(cx, |content, cx| content.follow(goal, window, cx));
        });
        Ok(())
    }

    fn is_nothing_at_work(&self) -> bool {
        let known = self.mia.known.borrow();
        known.under_way(Timestamp::now()).at_work.is_empty()
    }

    /// Brings the window to the front of `desktop`, and opens it if it is closed.
    async fn show_window(
        &self,
        desktop: Desktop,
        cx: &mut AsyncApp,
    ) -> Result<Entity<MainWindow>, Complaint> {
        let open = self
            .mia
            .window
            .borrow()
            .as_ref()
            .and_then(|it| it.upgrade());
        let was_open = open.is_some();
        let content = match open {
            Some(content) => content,
            None => {
                desktop.check()?;
                connect(desktop.environment.clone(), cx).await?;
                let state = self.mia.state(cx).await;
                let behind = Behind(self.mia.clone());
                let opening = cx.update(|cx| MainWindow::open(state, behind, cx));
                let content = opening.await.map_err(quoted(Complaint::NoGraphics))?;
                self.mia.window.replace(Some(content.downgrade()));
                self.mia.tray.take();
                content
            }
        };
        with_window(&content, cx, |window, cx| {
            let display = cx.graphical_environment().and_then(|it| it.x11_display);
            let display = display.as_ref().and_then(|display| display.to_str());
            match (x11_window(window), display, desktop.startup_id) {
                (Some(id), Some(display), Some(start)) => {
                    if let Err(error) = startup::finish(display, id, &start) {
                        eprintln!("mia cannot bring its window to the front: {error}");
                    }
                }
                _ if was_open => {
                    if let Some(token) = desktop.environment.activation_token {
                        gpui_platform_linux::use_activation_token(token);
                    }
                    window.activate_window();
                }
                // The desktop itself decides about a new window.
                _ => {}
            }
        });
        Ok(content)
    }

    /// The window is closed. mia goes on if there is something to do.
    async fn step_back(&self, cx: &mut AsyncApp) {
        // Someone may have asked for it again in the meantime.
        if !cx.update(|cx| cx.windows().is_empty()) {
            return;
        }
        self.mia.window.take();
        let environment = cx.update(|cx| cx.graphical_environment());
        let is_nothing = |mia: &Mia| mia.known.borrow().under_way(Timestamp::now()).is_nothing();
        let Some(environment) = environment.filter(|_| !is_nothing(&self.mia)) else {
            return cx.update(|cx| cx.quit());
        };
        // A new connection holds nothing of what the window needed for drawing. mia stays
        // connected to learn when the desktop ends.
        if let Err(complaint) = connect(environment.clone(), cx).await {
            complaint.tell();
            return cx.update(|cx| cx.quit());
        }
        let happens = self.happens.clone();
        let hear = move |wish, token| {
            let desktop = Desktop {
                environment: GraphicalEnvironment {
                    activation_token: token,
                    ..environment.clone()
                },
                startup_id: None,
            };
            let _ = happens.try_send(Happening::Tray(wish, desktop));
        };
        let known = self.mia.known.borrow().clone();
        let tray = cx.update(|cx| Tray::open(&known, hear, cx));
        self.mia.tray.replace(tray.await);
    }
}

/// Connects to a desktop, also if mia is connected already. No window may be open.
async fn connect(environment: GraphicalEnvironment, cx: &mut AsyncApp) -> Result<(), Complaint> {
    if cx.update(|cx| cx.graphical_environment()).is_some() {
        let left = cx.update(|cx| cx.request_windowing(WindowingRequest::Headless));
        left.await.map_err(quoted(Complaint::ClosedDesktop))?;
    }
    let request = WindowingRequest::Windowed(environment);
    let reached = cx.update(|cx| cx.request_windowing(request)).await;
    reached.map_err(quoted(Complaint::ClosedDesktop))
}

/// A complaint with all that is known of an error.
fn quoted<E: Display>(complaint: fn(String) -> Complaint) -> impl Fn(E) -> Complaint {
    move |error| complaint(format!("{error:#}"))
}

/// Does nothing if the user has closed the window in the meantime.
fn with_window(
    content: &Entity<MainWindow>,
    cx: &mut AsyncApp,
    act: impl FnOnce(&mut Window, &mut App),
) {
    let handle = content.read_with(cx, |content, _| content.handle());
    let _ = handle.update(cx, |_, window, cx| act(window, cx));
}

/// The number that the window has on an X server.
pub fn x11_window(window: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}
