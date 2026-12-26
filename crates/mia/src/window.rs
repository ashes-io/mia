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
    thread,
    time::{Duration, Instant},
};

use async_channel::Receiver;
use gpui_kit::{
    App, AppContext as _, AsyncApp, Entity, GraphicalEnvironment, QuitMode, Task, WeakEntity,
    Window, WindowingRequest,
};
use jiff::SignedDuration;
use mia_bridge::{DebugCall, DebugQuestion, Debugging, Responder, ToolResult};
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, Cancel, ChangedFile, Command, DataError, Event,
    FolderListing, Installation, KeptWorkflow, Loss, Matter, ModelSpec, Obstacle, OptionValue,
    Picture, PictureId, Profile, Refused, RemoteChange, RemoteLine, RemoteStatus, Run, Secret,
    SessionId, SessionInstructions, Space, Trouble, Workbench, Written,
};
use mia_engine::{Answer, Position};
use mia_keyring::SystemKeyring;
use mia_link::{
    Build, Called, End, Presence, Reply, Service, StoredTarget, open_remote_window, pair_device,
};
use mia_models::{CallError, Draft, Helper, Model, Provider};
use mia_service::{Call, Desktop, Mia, Notice, Noticeboard, Request, Wish, Word};
use mia_ui::{
    Assets, Away, Closeup, Earlier, Excerpt, Host, MainWindow, News, Page, TellReview, Warning,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::Value;

use self::browser::Linked;
use crate::{complaint::Complaint, debug::Desk, login::Login, reach, remote, startup};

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
            Wish::Show { .. } | Wish::Follow(_) | Wish::RemoteStatus | Wish::ChangeRemote(_) => {
                Complaint::NoDesktop
            }
        });
    }
    let build = Build::of_this_program()?;
    mia_service::watch_for_crashes(&mia.data);
    let outcome = Rc::new(RefCell::new(Ok(After::Nothing)));
    let restart = Rc::new(Cell::new(false));
    let (told, want_restart, itself, check_build) =
        (outcome.clone(), restart.clone(), mia.clone(), build.clone());
    gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        // Unlike a connection that is made at the start, one that is asked for may fail.
        .with_windowing(WindowingRequest::Headless)
        .run(move |cx| {
            mia_ui::init(cx);
            cx.spawn(async move |cx| {
                let after = match show(mia, build, call, want_restart, cx).await {
                    Ok(link) => link.last(cx).await,
                    Err(complaint) => Err(complaint),
                };
                *told.borrow_mut() = after;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    let after = outcome.replace(Ok(After::Nothing))?;
    if restart.get() || matches!(after, After::StartAgain) {
        if remote::load_target(&itself.data)?.is_some() {
            stop_local_service(&itself, &check_build);
        }
        return Err(itself.command().exec().into());
    }
    Ok(())
}

fn stop_local_service(mia: &Mia, build: &Build) {
    let _ = mia_link::end(&mia.run, End::Now);
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if matches!(mia_link::call(&mia.run, build), Ok(Called::Nobody)) {
            break;
        }
        thread::sleep(Duration::from_millis(25));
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
    restart: Rc<Cell<bool>>,
    cx: &mut AsyncApp,
) -> Result<Rc<Link>, Complaint> {
    let environment = GraphicalEnvironment {
        activation_token: call.desktop.activation_token().map(Into::into),
        ..GraphicalEnvironment::detect()
    };
    let request = WindowingRequest::Windowed(environment);
    let reached = cx.update(|cx| cx.request_windowing(request)).await;
    reached.map_err(quoted(Complaint::ClosedDesktop))?;

    let remote_target = remote::load_target(&mia.data)?;
    let (say, words) = async_channel::unbounded();
    let (debug_tx, debug_rx) = async_channel::unbounded();
    let (notice_tx, notice_rx) = async_channel::unbounded();
    let stops_again = Arc::new(AtomicBool::new(false));
    let is_again = stops_again.clone();
    let target_for_dial = remote_target.clone();
    let build_for_dial = build.clone();
    let service = cx.background_spawn(async move {
        let hear = move |word, reply| {
            if let Ok(word) = serde_json::from_value(word) {
                let _ = say.try_send((word, reply));
            }
        };
        if let Some(target) = target_for_dial {
            let debugging = if mia.is_debugged {
                Some(Debugging::open(&mia.run, &mia.data, move |q, a| {
                    let _ = debug_tx.try_send((q, a));
                })?)
            } else {
                None
            };
            let noticeboard = Noticeboard::new(move |about, token| {
                let _ = notice_tx.try_send((about, token));
            })
            .ok();
            let service = open_remote_window(target, Arc::new(SystemKeyring), build_for_dial, hear)
                .map_err(|e| Complaint::other(e.to_string()))?;
            return Ok::<_, Complaint>((service, mia, debugging, noticeboard));
        }
        let caller = reach(&mia, &build_for_dial)?;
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
        Ok::<_, Complaint>((caller.open_window(revive, hear)?, mia, None, None))
    });
    let (service, mia, debugging, noticeboard) = service.await?;
    let state = if matches!(service.current_presence(), Presence::Here) {
        service.workbench().next().await.ok_or_else(|| {
            Complaint::other(mia_language::Language::of_system().mia_has_just_ended())
        })?
    } else {
        Ok(Arc::new(Workbench::default()))
    };

    let link = Rc::new(Link {
        service,
        mia,
        build,
        remote_target,
        waiting: Cell::new(0),
        debug_busy: Cell::new(0),
        restart,
        _debugging: debugging,
        noticeboard,
        is_lost: Cell::new(false),
        stops_again,
        window: RefCell::default(),
    });
    let followed = match call.wish {
        Wish::Follow(matter) => matter,
        Wish::Show { .. } | Wish::Quit | Wish::RemoteStatus | Wish::ChangeRemote(_) => None,
    };
    let opening = cx.update(|cx| MainWindow::open(state, Behind(link.clone()), followed, cx));
    let window = opening.await.map_err(quoted(Complaint::NoGraphics))?;
    link.window.replace(Some(window.downgrade()));
    come_to_front(&window, &call.desktop, true, cx);
    if followed.is_none() {
        link.see_to(call.wish, cx);
    }
    link.tell_of_a_crash(cx);
    link.follow(words, debug_rx, notice_rx, cx);
    Ok(link)
}

/// The window and the service behind it.
struct Link {
    service: Service,
    mia: Mia,
    build: Build,
    remote_target: Option<StoredTarget>,
    waiting: Cell<usize>,
    debug_busy: Cell<usize>,
    restart: Rc<Cell<bool>>,
    _debugging: Option<Debugging>,
    noticeboard: Option<Noticeboard>,
    /// The service is gone and could not be started again.
    is_lost: Cell<bool>,
    /// That was not even tried, because it has been started again just before.
    stops_again: Arc<AtomicBool>,
    window: RefCell<Option<WeakEntity<MainWindow>>>,
}

impl Link {
    /// Keeps the window up to date and does there what the service says.
    fn follow(
        self: &Rc<Self>,
        words: Receiver<(Word, Reply)>,
        debug_rx: Receiver<(DebugQuestion, Responder<ToolResult>)>,
        notice_rx: Receiver<(Option<Matter>, Option<String>)>,
        cx: &mut AsyncApp,
    ) {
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
        let (link, mut waiting) = (self.clone(), self.service.waiting());
        cx.spawn(async move |cx| {
            while let Some(count) = waiting.next().await {
                link.waiting.set(count);
                link.with_window(cx, |window, cx| window.note_waiting(cx));
            }
        })
        .detach();
        let link = self.clone();
        cx.spawn(async move |cx| {
            while let Ok((about, token)) = notice_rx.recv().await {
                if let Some(window) = link.window() {
                    let desktop = Desktop::here().with_token(token);
                    come_to_front(&window, &desktop, false, cx);
                }
                link.see_to(Wish::Follow(about), cx);
            }
        })
        .detach();
        let link = self.clone();
        let mut local_desk = None;
        cx.spawn(async move |cx| {
            while let Ok((question, answer)) = debug_rx.recv().await {
                if matches!(question.clone().read(), Ok(DebugCall::Mia(_))) {
                    let _ =
                        answer.send(ToolResult::error("Mia's service runs on another computer"));
                    continue;
                }
                let Some(window) = link.window() else {
                    let _ = answer.send(ToolResult::error("the window has closed meanwhile"));
                    continue;
                };
                let handle = window.read_with(cx, |window, _| window.handle());
                let desk = local_desk.get_or_insert_with(|| Rc::new(Desk::new(handle)));
                let desk = desk.clone();
                let busy = link.clone();
                busy.debug_busy.set(busy.debug_busy.get() + 1);
                cx.spawn(async move |cx| {
                    let result = desk.answer(question, cx).await;
                    let _ = answer.send(result.unwrap_or_else(ToolResult::error));
                    busy.debug_busy.set(busy.debug_busy.get().saturating_sub(1));
                })
                .detach();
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
                    Word::Notice { title, body, about } => {
                        if let Some(board) = &link.noticeboard {
                            board.show(Notice { title, body, about });
                        } else {
                            let _ = mia_service::show_notice(&title, &body);
                        }
                    }
                    Word::Debug(question) => {
                        let Some(window) = link.window() else {
                            continue;
                        };
                        let handle = window.read_with(cx, |window, _| window.handle());
                        let desk = debugged.get_or_insert_with(|| Rc::new(Desk::new(handle)));
                        let desk = desk.clone();
                        let busy = link.clone();
                        busy.debug_busy.set(busy.debug_busy.get() + 1);
                        // One may wait for what another one does.
                        cx.spawn(async move |cx| {
                            let result = desk.answer(question, cx).await;
                            let result = result.unwrap_or_else(ToolResult::error);
                            reply.send(
                                serde_json::to_value(result).expect("a result is plain data"),
                            );
                            busy.debug_busy.set(busy.debug_busy.get().saturating_sub(1));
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
                Presence::Failed(_) if self.stops_again.load(Relaxed) => {
                    was_gone = true;
                    Some(Away::Again)
                }
                Presence::Failed(reason) => {
                    was_gone = true;
                    Some(Away::Lost(reason))
                }
                Presence::Replaced(_) => return Ok(After::StartAgain),
                Presence::Ended => break,
            };
            self.with_window(cx, |window, cx| window.miss_service(away, cx));
        }
        Ok(After::Nothing)
    }

    /// Whether there was a crash that the user has not heard of, either of this window or of the
    /// service behind it.
    fn tell_of_a_crash(self: &Rc<Self>, cx: &mut AsyncApp) -> bool {
        if let Some(report) = mia_service::left_behind(&self.mia.data) {
            let warning = Warning::Crashed(report);
            self.with_window(cx, |window, cx| window.warn(warning, cx));
            return true;
        }
        let asked = self.ask(Request::TakeCrashReport);
        let link = self.clone();
        cx.spawn(async move |cx| {
            let Ok(value) = asked.get().await else { return };
            let Ok(Some(text)) = serde_json::from_value::<Option<String>>(value) else {
                return;
            };
            let _ = mia_store::create_folder(&link.mia.data);
            let local_report = link.mia.data.join("service-crash.txt");
            if std::fs::write(&local_report, text).is_ok() {
                let warning = Warning::Crashed(local_report);
                link.with_window(cx, |window, cx| window.warn(warning, cx));
            }
        })
        .detach();
        false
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
            Wish::RemoteStatus | Wish::ChangeRemote(_) => {}
        }
    }

    /// Closes the window and leaves the loop once any debug reply in flight has gone out.
    async fn restart_window(self: Rc<Self>, cx: &mut AsyncApp) {
        self.restart.set(true);
        while self.debug_busy.get() > 0 {
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        cx.background_executor()
            .timer(Duration::from_millis(30))
            .await;
        if let Some(window) = self.window() {
            in_window(&window, cx, |window, _| window.remove_window());
        }
        cx.update(|cx| cx.quit());
    }

    fn window(&self) -> Option<Entity<MainWindow>> {
        self.window.borrow().as_ref()?.upgrade()
    }

    /// The data folder that the window's settings and trouble screens describe: the service's own.
    fn service_folder(&self) -> &Path {
        self.remote_target
            .as_ref()
            .and_then(|t| t.data_folder.as_deref())
            .unwrap_or(&self.mia.data)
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
                    folder: link.service_folder().to_path_buf(),
                };
                link.with_window(cx, |window, cx| window.show(Err(trouble), cx));
                Ok(())
            }
            answer => answer,
        })
    }

    fn quit(&self, cx: &mut App) {
        if !self.is_here() {
            cx.quit();
            return;
        }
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
        self.0.service_folder()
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

    fn is_here(&self) -> bool {
        self.0.remote_target.is_none()
    }

    fn clock_offset(&self) -> SignedDuration {
        self.0.service.clock_offset()
    }

    fn remote_line(&self) -> Option<RemoteLine> {
        let target = self.0.remote_target.as_ref()?;
        Some(RemoteLine {
            device_id: target.device_id,
            service_name: target.service_name.clone(),
            address: target.address.clone(),
        })
    }

    fn waiting_to_send(&self) -> usize {
        self.0.waiting.get()
    }

    fn remote_status(&self, cx: &mut App) -> Task<Result<RemoteStatus, Refused>> {
        let asked = self.0.ask(Request::RemoteStatus);
        cx.spawn(async move |_| {
            let value = asked.get().await?;
            serde_json::from_value(value).map_err(|e| Refused::Unreadable(e.to_string()))
        })
    }

    fn change_remote(
        &self,
        change: RemoteChange,
        cx: &mut App,
    ) -> Task<Result<RemoteStatus, Refused>> {
        let asked = self.0.ask(Request::ChangeRemote(change));
        cx.spawn(async move |_| {
            let value = asked.get().await?;
            serde_json::from_value(value).map_err(|e| Refused::Unreadable(e.to_string()))?
        })
    }

    fn connect_device(
        &self,
        device_name: &str,
        code: &str,
        cx: &mut App,
    ) -> Task<Result<RemoteLine, String>> {
        let name = if device_name.trim().is_empty() {
            remote::default_device_name()
        } else {
            device_name.trim().to_owned()
        };
        let code = code.trim().to_owned();
        let data = self.0.mia.data.clone();
        let build = self.0.build.clone();
        let link = self.0.clone();
        let paired = cx.background_spawn(async move {
            let (target, _caller) =
                pair_device(&code, &name, &SystemKeyring, &build).map_err(|e| e.to_string())?;
            remote::save_target(&data, &target).map_err(|e| e.to_string())?;
            Ok::<_, String>(RemoteLine {
                device_id: target.device_id,
                service_name: target.service_name,
                address: target.address,
            })
        });
        cx.spawn(async move |cx| {
            let line = paired.await?;
            link.restart_window(cx).await;
            Ok(line)
        })
    }

    fn disconnect_device(&self, cx: &mut App) -> Task<Result<(), Refused>> {
        let data = self.0.mia.data.clone();
        let link = self.0.clone();
        let removed = cx.background_spawn(async move {
            remote::remove_target(&data).map_err(|e| Refused::NotWritten(e.to_string()))
        });
        cx.spawn(async move |cx| {
            removed.await?;
            link.restart_window(cx).await;
            Ok(())
        })
    }

    fn list_folder(
        &self,
        path: Option<PathBuf>,
        cx: &mut App,
    ) -> Task<Result<FolderListing, Refused>> {
        let listed = self.0.service.list_folder(path);
        cx.spawn(async move |_| listed.get().await)
    }

    fn keep_file(
        &self,
        session: Option<SessionId>,
        name: String,
        content: Vec<u8>,
        cx: &mut App,
    ) -> Task<Result<PathBuf, Refused>> {
        let kept = self.0.service.keep_file(session, name, content);
        cx.spawn(async move |_| kept.get().await)
    }

    fn starts_at_login(&self) -> Option<bool> {
        if !self.is_here() {
            return None;
        }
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

    fn instructions(
        &self,
        session: SessionId,
        cx: &mut App,
    ) -> Task<Result<SessionInstructions, Refused>> {
        let instructions = self.0.service.instructions(session);
        cx.spawn(async move |_| instructions.get().await)
    }

    fn workflows(&self, space: Space, cx: &mut App) -> Task<Result<Vec<KeptWorkflow>, Refused>> {
        let workflows = self.0.service.workflows(space);
        cx.spawn(async move |_| workflows.get().await)
    }

    fn keep_workflow(
        &self,
        space: Space,
        name: String,
        script: String,
        cx: &mut App,
    ) -> Task<Result<(), Refused>> {
        let kept = self.0.service.keep_workflow(space, name, script);
        cx.spawn(async move |_| kept.get().await)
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
                    eprintln!("Mia cannot bring its window to the front: {error}");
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
