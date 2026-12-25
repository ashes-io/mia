//! A window of mia: a program of its own that shows what the service tells it, and tells the
//! service what the user wants. Nothing is lost when it is gone.

mod browser;

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fmt::Display,
    io,
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use async_channel::Receiver;
use gpui_kit::{
    App, AppContext as _, AsyncApp, Entity, GraphicalEnvironment, QuitMode, Task, WeakEntity,
    Window, WindowingRequest,
};
use mia_bridge::{Debugging, ToolResult};
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, Cancel, ChangedFile, Command, DataError, Event,
    Installation, Loss, ModelSpec, Obstacle, OptionValue, Picture, PictureId, Profile, Refused,
    Run, Secret, SessionId, Space, Trouble, Written,
};
use mia_engine::{Answer, Position};
use mia_link::{Build, Presence, Reply, Service};
use mia_models::{CallError, Draft, Helper, Model, Provider};
use mia_service::{Call, Desktop, Mia, Request, Wish, Word};
use mia_ui::{
    Assets, Away, Closeup, Earlier, Excerpt, Host, MainWindow, News, Page, TellReview, Warning,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::Value;

use self::browser::Linked;
use crate::{complaint::Complaint, debug::Desk, login::Login, reach, startup};

/// How many entries of a transcript are fetched with each step back.
const PAGE: u32 = 100;

/// A service that has been started again and is gone after less than this has the same trouble once
/// more. Then the user decides about the next attempt.
const AT_ONCE: Duration = Duration::from_secs(60);

/// Opens a window, sees to what the user has called for, and returns when the window is closed.
pub fn open(mia: Mia, call: Call) -> Result<(), Complaint> {
    if !call.desktop.has_display() {
        return Err(match call.wish {
            Wish::Quit => Complaint::AtWork,
            Wish::Show { .. } | Wish::Follow(_) => Complaint::NoDesktop,
        });
    }
    let build = Build::of_this_program()?;
    mia_service::watch_for_crashes(&mia.data);
    let outcome = Rc::new(RefCell::new(Ok(After::Nothing)));
    let (told, itself) = (outcome.clone(), mia.clone());
    gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        // Unlike a connection that is made at the start, one that is asked for may fail.
        .with_windowing(WindowingRequest::Headless)
        .run(move |cx| {
            mia_ui::init(cx);
            cx.spawn(async move |cx| {
                let after = match show(mia, build, call, cx).await {
                    Ok(link) => link.last(cx).await,
                    Err(complaint) => Err(complaint),
                };
                *told.borrow_mut() = after;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    match outcome.replace(Ok(After::Nothing))? {
        After::Nothing => Ok(()),
        After::StartAgain => Err(itself.command().exec().into()),
    }
}

/// What this program does once its window is closed.
enum After {
    Nothing,
    /// The mia that lies there now is another one, and the service is of that.
    StartAgain,
}

/// Opens the window on what the service knows.
async fn show(
    mia: Mia,
    build: Build,
    call: Call,
    cx: &mut AsyncApp,
) -> Result<Rc<Link>, Complaint> {
    let environment = GraphicalEnvironment {
        activation_token: call.desktop.activation_token().map(Into::into),
        ..GraphicalEnvironment::detect()
    };
    let request = WindowingRequest::Windowed(environment);
    let reached = cx.update(|cx| cx.request_windowing(request)).await;
    reached.map_err(quoted(Complaint::ClosedDesktop))?;

    let (say, words) = async_channel::unbounded();
    let stops_again = Arc::new(AtomicBool::new(false));
    let is_again = stops_again.clone();
    let service = cx.background_spawn(async move {
        let caller = reach(&mia, &build)?;
        // It is that also for a window that somebody else has opened, and if it has to start again.
        let is_debugged = Debugging::is_open(&mia.run);
        let mia = Mia { is_debugged, ..mia };
        let itself = mia.clone();
        let revived = Cell::new(None::<Instant>);
        let revive = move || {
            let is_soon = |it: Instant| it.elapsed() < AT_ONCE;
            is_again.store(revived.take().is_some_and(is_soon), Relaxed);
            if is_again.load(Relaxed) {
                return Err(io::Error::other("it has stopped again"));
            }
            revived.set(Some(Instant::now()));
            mia_service::start(&itself)
        };
        let hear = move |word, reply| {
            if let Ok(word) = serde_json::from_value(word) {
                let _ = say.try_send((word, reply));
            }
        };
        Ok::<_, Complaint>((caller.open_window(revive, hear)?, mia))
    });
    let (service, mia) = service.await?;
    let state = service.workbench().next().await;
    let state = state.ok_or_else(|| {
        Complaint::other(mia_language::Language::of_system().mia_has_just_ended())
    })?;

    let link = Rc::new(Link {
        service,
        mia,
        is_lost: Cell::new(false),
        stops_again,
        window: RefCell::default(),
    });
    let followed = match call.wish {
        Wish::Follow(matter) => matter,
        Wish::Show { .. } | Wish::Quit => None,
    };
    let opening = cx.update(|cx| MainWindow::open(state, Behind(link.clone()), followed, cx));
    let window = opening.await.map_err(quoted(Complaint::NoGraphics))?;
    link.window.replace(Some(window.downgrade()));
    come_to_front(&window, &call.desktop, true, cx);
    if followed.is_none() {
        link.see_to(call.wish, cx);
    }
    link.tell_of_a_crash(cx);
    link.follow(words, cx);
    Ok(link)
}

/// The window and the service behind it.
struct Link {
    service: Service,
    mia: Mia,
    /// The service is gone and could not be started again.
    is_lost: Cell<bool>,
    /// That was not even tried, because it has been started again just before.
    stops_again: Arc<AtomicBool>,
    window: RefCell<Option<WeakEntity<MainWindow>>>,
}

impl Link {
    /// Keeps the window up to date and does there what the service says.
    fn follow(self: &Rc<Self>, words: Receiver<(Word, Reply)>, cx: &mut AsyncApp) {
        self.tell_who_looks(cx);
        if let Some(window) = self.window() {
            let link = self.clone();
            in_window(&window, cx, |shown, cx| {
                window.update(cx, |_, cx| {
                    cx.observe_window_activation(shown, move |_, shown, _| {
                        link.say_who_looks(shown);
                    })
                    .detach();
                });
            });
        }
        let (link, mut news) = (self.clone(), self.service.workbench());
        cx.spawn(async move |cx| {
            while let Some(state) = news.next().await {
                link.with_window(cx, |window, cx| window.show(state, cx));
            }
        })
        .detach();
        let link = self.clone();
        let mut debugged = None;
        cx.spawn(async move |cx| {
            while let Ok((word, reply)) = words.recv().await {
                match word {
                    Word::Close => {
                        if let Some(window) = link.window() {
                            in_window(&window, cx, |window, _| window.remove_window());
                        }
                    }
                    Word::Called(call) => {
                        if let Some(window) = link.window() {
                            come_to_front(&window, &call.desktop, false, cx);
                        }
                        link.see_to(call.wish, cx);
                    }
                    Word::SilentShell(shell) => {
                        let warning = Warning::SilentShell(shell);
                        link.with_window(cx, |window, cx| window.warn(warning, cx));
                    }
                    Word::Debug(question) => {
                        let Some(window) = link.window() else {
                            continue;
                        };
                        let handle = window.read_with(cx, |window, _| window.handle());
                        let desk = debugged.get_or_insert_with(|| Rc::new(Desk::new(handle)));
                        let desk = desk.clone();
                        // One may wait for what another one does.
                        cx.spawn(async move |cx| {
                            let result = desk.answer(question, cx).await;
                            let result = result.unwrap_or_else(ToolResult::error);
                            reply.send(
                                serde_json::to_value(result).expect("a result is plain data"),
                            );
                        })
                        .detach();
                    }
                }
            }
        })
        .detach();
    }

    /// Says in the window when the service is gone and when it is back. Returns what is left to
    /// do when the window has to close because of the service.
    async fn last(self: &Rc<Self>, cx: &mut AsyncApp) -> Result<After, Complaint> {
        let mut presence = self.service.presence();
        let mut was_gone = false;
        while let Some(presence) = presence.next().await {
            self.is_lost.set(matches!(presence, Presence::Failed(_)));
            let away = match presence {
                Presence::Here if was_gone => {
                    was_gone = false;
                    self.tell_who_looks(cx);
                    if !self.tell_of_a_crash(cx) {
                        self.with_window(cx, |window, cx| window.warn(Warning::Returned, cx));
                    }
                    None
                }
                Presence::Here => continue,
                Presence::Gone => {
                    was_gone = true;
                    Some(Away::Returning)
                }
                Presence::Failed(_) if self.stops_again.load(Relaxed) => Some(Away::Again),
                Presence::Failed(reason) => Some(Away::Lost(reason)),
                Presence::Replaced(_) => return Ok(After::StartAgain),
                Presence::Ended => break,
            };
            self.with_window(cx, |window, cx| window.miss_service(away, cx));
        }
        Ok(After::Nothing)
    }

    /// Whether there was a crash that the user has not heard of.
    fn tell_of_a_crash(&self, cx: &mut AsyncApp) -> bool {
        let report = mia_service::left_behind(&self.mia.data);
        let is_news = report.is_some();
        if let Some(report) = report {
            let warning = Warning::Crashed(report);
            self.with_window(cx, |window, cx| window.warn(warning, cx));
        }
        is_news
    }

    fn ask(&self, request: Request) -> Answer<Value> {
        let request = serde_json::to_value(request).expect("a request is plain data");
        self.service.ask(request)
    }

    /// Tells the service whether the user looks at the window, and so is not to be called.
    fn tell_who_looks(&self, cx: &mut AsyncApp) {
        if let Some(window) = self.window() {
            in_window(&window, cx, |window, _| self.say_who_looks(window));
        }
    }

    fn say_who_looks(&self, window: &Window) {
        drop(self.ask(Request::IsSeen(window.is_window_active())));
    }

    fn see_to(&self, wish: Wish, cx: &mut AsyncApp) {
        let Some(window) = self.window() else { return };
        match wish {
            Wish::Show { folder: None } => {}
            // The service has made it a project already.
            Wish::Show { folder: Some(_) } => {
                window.update(cx, |window, cx| window.go(Page::Projects, cx));
            }
            Wish::Follow(about) => in_window(&window, cx, |shown, cx| {
                window.update(cx, |window, cx| window.follow(about, shown, cx));
            }),
            Wish::Quit => in_window(&window, cx, |shown, cx| {
                window.update(cx, |window, cx| window.quit(shown, cx));
            }),
        }
    }

    fn window(&self) -> Option<Entity<MainWindow>> {
        self.window.borrow().as_ref()?.upgrade()
    }

    /// Does nothing if the user has closed the window in the meantime.
    fn with_window(
        &self,
        cx: &mut AsyncApp,
        act: impl FnOnce(&mut MainWindow, &mut gpui_kit::Context<MainWindow>),
    ) {
        if let Some(window) = self.window() {
            window.update(cx, act);
        }
    }

    /// Part of a transcript, with the way to what is before it.
    fn excerpt(
        self: &Rc<Self>,
        session: SessionId,
        events: Vec<Event>,
        before: Option<Position>,
    ) -> Excerpt {
        let earlier = before.map(|before| -> Earlier {
            let link = self.clone();
            Box::new(move |cx| {
                let page = link.service.earlier(session, before, PAGE);
                let link = link.clone();
                cx.spawn(async move |_| {
                    let page = page.get().await?;
                    Ok(link.excerpt(session, page.events, page.earlier))
                })
            })
        });
        Excerpt { events, earlier }
    }
}

/// The mia that the window sees.
struct Behind(Rc<Link>);

impl Host for Behind {
    fn send(&self, command: Command, cx: &mut App) -> Task<Result<(), Refused>> {
        let link = self.0.clone();
        if command == Command::Retry && link.is_lost.get() {
            link.service.try_again();
            return Task::ready(Ok(()));
        }
        let answer = link.service.send(command);
        cx.spawn(async move |cx| match answer.get().await {
            Err(Refused::NotSaved(reason)) => {
                let trouble = Trouble {
                    cause: DataError::Unreachable(reason),
                    folder: link.mia.data.clone(),
                };
                link.with_window(cx, |window, cx| window.show(Err(trouble), cx));
                Ok(())
            }
            answer => answer,
        })
    }

    fn quit(&self, cx: &mut App) {
        let heard = self.0.ask(Request::Quit);
        cx.spawn(async move |cx| {
            // If nobody hears it, there is no service left to end.
            let _ = heard.get().await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    fn watch(&self, session: SessionId, closeup: WeakEntity<Closeup>, cx: &mut App) -> Task<()> {
        let link = self.0.clone();
        let mut news = link.service.session(session);
        cx.spawn(async move |cx| {
            while let Some(it) = news.next().await {
                let news = News {
                    excerpt: link.excerpt(session, it.events, it.earlier),
                    live: it.live,
                    terminal: it.terminal,
                };
                let heard = closeup.update(cx, |closeup, cx| closeup.hear(news, cx));
                if heard.is_err() {
                    break;
                }
            }
        })
    }

    fn follow_review(&self, session: SessionId, tell: TellReview, cx: &mut App) -> Task<()> {
        let mut reviews = self.0.service.review(session);
        cx.spawn(async move |cx| {
            while let Some(review) = reviews.next().await {
                cx.update(|cx| tell(review, cx));
            }
        })
    }

    fn compare(
        &self,
        session: SessionId,
        file: &ChangedFile,
        cx: &mut App,
    ) -> Task<Result<String, Refused>> {
        let lines = self.0.service.compare(session, file.clone());
        cx.spawn(async move |_| lines.get().await)
    }

    fn loss(&self, session: SessionId, cx: &mut App) -> Task<Result<Loss, Refused>> {
        let loss = self.0.service.loss(session);
        cx.spawn(async move |_| loss.get().await)
    }

    fn draft_about_changes(
        &self,
        session: SessionId,
        helper: Helper,
        cx: &mut App,
    ) -> Task<Result<Draft, Refused>> {
        let service = &self.0.service;
        let draft = service.draft_about_changes(session, helper);
        cx.spawn(async move |_| draft.get().await)
    }

    fn folder(&self) -> &Path {
        &self.0.mia.data
    }

    fn keep_picture(
        &self,
        session: SessionId,
        id: PictureId,
        picture: Picture,
        cx: &mut App,
    ) -> Task<Result<PathBuf, Refused>> {
        let kept = self.0.service.keep_picture(session, id, picture);
        cx.spawn(async move |_| kept.get().await)
    }

    fn picture(
        &self,
        session: Option<SessionId>,
        id: PictureId,
        cx: &mut App,
    ) -> Task<Result<Picture, Refused>> {
        let picture = self.0.service.picture(session, id);
        cx.spawn(async move |_| picture.get().await)
    }

    fn is_debugged(&self) -> bool {
        self.0.mia.is_debugged
    }

    fn starts_at_login(&self) -> Option<bool> {
        let login = (!self.0.mia.is_apart).then(Login::of_the_user)?.ok()?;
        Some(login.starts_mia())
    }

    fn start_at_login(&self, starts: bool) -> Result<(), Refused> {
        let set = || match (Login::of_the_user()?, starts) {
            (login, true) => login.start(&self.0.mia.program),
            (login, false) => login.do_not_start(),
        };
        set().map_err(|error| Refused::NotWritten(error.to_string()))
    }

    fn agents(&self, settings: &AgentSettings) -> Vec<Profile> {
        self.0.service.agents(settings)
    }

    fn find(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Installation, Obstacle>> {
        let found = self.0.service.find(agent.clone());
        cx.spawn(async move |_| {
            found.get().await.map_err(|refused| match refused {
                Refused::Agent(obstacle) => obstacle,
                refused => Obstacle::Failed(refused.to_string()),
            })
        })
    }

    fn models(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Vec<ModelSpec>, Refused>> {
        let models = self.0.service.models(agent.clone());
        cx.spawn(async move |_| models.get().await)
    }

    fn store_variable(
        &self,
        agent: &AgentId,
        name: &str,
        secret: Secret,
        cx: &mut App,
    ) -> Task<Result<(), Refused>> {
        let stored = self
            .0
            .service
            .store_variable(agent.clone(), name.to_owned(), secret);
        cx.spawn(async move |_| stored.get().await)
    }

    fn delete_variable(
        &self,
        agent: &AgentId,
        name: &str,
        cx: &mut App,
    ) -> Task<Result<(), Refused>> {
        let deleted = self
            .0
            .service
            .delete_variable(agent.clone(), name.to_owned());
        cx.spawn(async move |_| deleted.get().await)
    }

    fn store_key(
        &self,
        provider: &Provider,
        key: Secret,
        cx: &mut App,
    ) -> Task<Result<(), CallError>> {
        let stored = self.0.service.store_key(provider.clone(), key);
        cx.spawn(async move |_| {
            stored
                .get()
                .await
                .unwrap_or_else(|why| Err(key_failed(why)))
        })
    }

    fn delete_key(&self, provider: &Provider, cx: &mut App) -> Task<Result<(), CallError>> {
        let deleted = self.0.service.delete_key(provider.clone());
        cx.spawn(async move |_| {
            deleted
                .get()
                .await
                .unwrap_or_else(|why| Err(key_failed(why)))
        })
    }

    fn check_key(&self, provider: &Provider, cx: &mut App) -> Task<Result<(), CallError>> {
        let checked = self.0.service.check_key(provider.clone());
        cx.spawn(async move |_| {
            checked
                .get()
                .await
                .unwrap_or_else(|why| Err(key_failed(why)))
        })
    }

    fn list_models(
        &self,
        provider: &Provider,
        cancel: Cancel,
        cx: &mut App,
    ) -> Task<Result<Vec<Model>, CallError>> {
        let listed = self.0.service.list_models(provider.clone(), cancel.clone());
        cx.spawn(async move |_| {
            listed
                .get()
                .await
                .unwrap_or_else(|why| Err(call_failed(why, &cancel)))
        })
    }

    fn test_model(
        &self,
        provider: &Provider,
        model: &Model,
        options: &BTreeMap<String, OptionValue>,
        cancel: Cancel,
        cx: &mut App,
    ) -> Task<Result<Duration, CallError>> {
        let tested = self.0.service.test_model(
            provider.clone(),
            model.clone(),
            options.clone(),
            cancel.clone(),
        );
        cx.spawn(async move |_| {
            tested
                .get()
                .await
                .unwrap_or_else(|why| Err(call_failed(why, &cancel)))
        })
    }

    fn runs(
        &self,
        automation: AutomationId,
        limit: u32,
        cx: &mut App,
    ) -> Task<Result<Vec<Run>, Refused>> {
        let runs = self.0.service.runs(automation, limit);
        cx.spawn(async move |_| runs.get().await)
    }

    fn files(
        &self,
        space: Space,
        cx: &mut App,
    ) -> Task<Result<BTreeMap<BotFile, Written>, Refused>> {
        let files = self.0.service.files(space);
        cx.spawn(async move |_| Ok(files.get().await?.into_iter().collect()))
    }

    fn browser(&self) -> Rc<dyn mia_ui::Browser> {
        Rc::new(Linked::new(self.0.clone()))
    }
}

/// Brings the window to the front with what the user's last press has given.
fn come_to_front(window: &Entity<MainWindow>, desktop: &Desktop, is_new: bool, cx: &mut AsyncApp) {
    in_window(window, cx, |window, cx| {
        let display = cx.graphical_environment().and_then(|it| it.x11_display);
        let display = display.as_ref().and_then(|display| display.to_str());
        match (x11_window(window), display, desktop.startup_id()) {
            (Some(id), Some(display), Some(start)) => {
                if let Err(error) = startup::finish(display, id, start) {
                    eprintln!("mia cannot bring its window to the front: {error}");
                }
            }
            // The desktop itself decides about a new window.
            _ if is_new => {}
            _ => {
                if let Some(token) = desktop.activation_token() {
                    gpui_platform_linux::use_activation_token(token.into());
                }
                window.activate_window();
            }
        }
    });
}

/// Does nothing if the user has closed the window in the meantime.
fn in_window(
    window: &Entity<MainWindow>,
    cx: &mut AsyncApp,
    act: impl FnOnce(&mut Window, &mut App),
) {
    let handle = window.read_with(cx, |window, _| window.handle());
    let _ = handle.update(cx, |_, window, cx| act(window, cx));
}

/// The number that the window has on an X server.
pub fn x11_window(window: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

/// A complaint with all that is known of an error.
fn quoted<E: Display>(complaint: fn(String) -> Complaint) -> impl Fn(E) -> Complaint {
    move |error| complaint(format!("{error:#}"))
}

fn key_failed(refused: Refused) -> CallError {
    match refused {
        Refused::NotEncrypted => CallError::NotEncrypted,
        refused => CallError::Keyring(refused.to_string()),
    }
}

fn call_failed(refused: Refused, cancel: &Cancel) -> CallError {
    match refused {
        _ if cancel.is_canceled() => CallError::Cancelled,
        Refused::NotEncrypted => CallError::NotEncrypted,
        refused => CallError::Broken(refused.to_string()),
    }
}
