//! A window of mia: a program of its own that shows what the service tells it, and tells the
//! service what the user wants. Nothing is lost when it is gone.

mod browser;

#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fmt::Display,
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Entity, GraphicalEnvironment, QuitMode, Subscription, Task,
    WeakEntity, Window, WindowingRequest,
};
use jiff::SignedDuration;
use mia_bridge::{DebugCall, DebugQuestion, Debugging, PageCall, Responder, ToolResult};
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, ChangedFile, ClientEnvironments, Command,
    ConnectError, DataError, DeviceId, EnvironmentTarget, Event, FolderListing, Installation,
    KeptWorkflow, Loss, Matter, ModelSpec, Obstacle, Picture, PictureId, Profile, ProjectId,
    Refused, RemoteChange, RemoteLine, RemoteStatus, Run, Secret, SessionId, SessionInstructions,
    Space, Trouble, Workbench, Written,
};
use mia_engine::{Answer, Position};
use mia_keyring::SystemKeyring;
use mia_link::{
    Build, Called, Presence, Reply, Service, StoredTarget, open_remote_window, pair_device,
};
use mia_models::{Draft, Helper};
use mia_service::{Call, Desktop, Mia, Notice, Noticeboard, Request, Wish, Word};
use mia_ui::{
    Assets, Away, Closeup, Earlier, Excerpt, Host, MainWindow, News, Page, TellReview, Warning,
};
#[cfg(unix)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde_json::Value;

use self::browser::Linked;
#[cfg(unix)]
use crate::startup;
use crate::{complaint::Complaint, debug::Desk, login::Login, reach, remote};

/// How many entries of a transcript are fetched with each step back.
const PAGE: u32 = 100;

/// A service that has been started again and is gone after less than this has the same trouble once
/// more. Then the user decides about the next attempt.
const AT_ONCE: Duration = Duration::from_secs(60);

/// How long a live switch waits for an online old service to acknowledge flushed window memory.
const FLUSH_CAP: Duration = Duration::from_millis(150);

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
    let (told, itself) = (outcome.clone(), mia.clone());
    gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        // Unlike a connection that is made at the start, one that is asked for may fail.
        .with_windowing(WindowingRequest::Headless)
        .run(move |cx| {
            mia_ui::init(cx);
            cx.spawn(async move |cx| {
                let after = run_window(mia, build, call, cx).await;
                *told.borrow_mut() = after;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    let after = outcome.replace(Ok(After::Nothing))?;
    if matches!(after, After::StartAgain) {
        #[cfg(unix)]
        return Err(itself.command().exec().into());
        #[cfg(windows)]
        {
            crate::disinherit_std_handles();
            itself.command().spawn()?;
            return Ok(());
        }
    }
    Ok(())
}

/// What this program does once its window is closed.
enum After {
    Nothing,
    /// The mia that lies there now is another one, and the service is of that.
    StartAgain,
}

enum SwitchAction {
    Switch(EnvironmentTarget),
    RefreshEnvironments,
}

enum LoopEvent {
    Switch(SwitchAction),
    PresenceDone(u64, Result<After, Complaint>),
}

struct Dialed {
    service: Service,
    mia: Mia,
    remote_target: Option<StoredTarget>,
    environments: ClientEnvironments,
    stops_again: Arc<AtomicBool>,
    debugging: Option<Debugging>,
    pending_debug_tx: Option<Sender<(DebugQuestion, Responder<ToolResult>)>>,
    noticeboard: Option<Noticeboard>,
    words: Receiver<(Word, Reply)>,
    debug_rx: Receiver<(DebugQuestion, Responder<ToolResult>)>,
    notice_rx: Receiver<(Option<Matter>, Option<String>)>,
}

/// All resources owned by the currently active environment connection. Calling [`Self::close`]
/// during a live switch closes the underlying service connection immediately; dropping on window
/// exit cancels follower tasks while letting `Desk`'s release hook flush final window state before
/// the last `Rc<Link>` closes `Service`.
struct ActiveConnection {
    link: Rc<Link>,
    tasks: Vec<Task<()>>,
    _activation: Option<Subscription>,
    debugging: Rc<RefCell<Option<Debugging>>>,
    pending_debug_tx: Option<Sender<(DebugQuestion, Responder<ToolResult>)>>,
    closed: Arc<AtomicBool>,
}

impl ActiveConnection {
    fn close(self) {
        self.closed.store(true, Relaxed);
        drop(self.tasks);
        self.debugging.borrow_mut().take();
        self.link.noticeboard.borrow_mut().take();
        self.link.service.close();
    }
}

/// Opens the window on the active environment and stays alive across live environment switches.
async fn run_window(
    mia: Mia,
    build: Build,
    call: Call,
    cx: &mut AsyncApp,
) -> Result<After, Complaint> {
    #[cfg(unix)]
    let environment = GraphicalEnvironment {
        activation_token: call.desktop.activation_token().map(Into::into),
        ..GraphicalEnvironment::detect()
    };
    #[cfg(windows)]
    let environment = GraphicalEnvironment::detect();
    let request = WindowingRequest::Windowed(environment);
    let reached = cx.update(|cx| cx.request_windowing(request)).await;
    reached.map_err(quoted(Complaint::ClosedDesktop))?;

    let (loop_tx, loop_rx) = async_channel::unbounded::<LoopEvent>();
    let registry = remote::load_registry(&mia.data)?;
    let initial_target = registry.active;
    let initial_desktop = call.desktop.clone();
    let dialed =
        dial_environment(&mia, &build, initial_target, initial_desktop.clone(), cx).await?;
    let initial_state = initial_workbench(&dialed.service).await?;
    let initial_mia = dialed.mia.clone();

    let (link, mut active) = build_link(dialed, &build, &loop_tx);
    let followed = match call.wish {
        Wish::Follow(matter) => matter,
        Wish::Show { .. } | Wish::Quit | Wish::RemoteStatus | Wish::ChangeRemote(_) => None,
    };
    let opening =
        cx.update(|cx| MainWindow::open(initial_state, Behind(link.clone()), followed, cx));
    let window = opening.await.map_err(quoted(Complaint::NoGraphics))?;
    let weak_window = window.downgrade();
    link.window.replace(Some(weak_window.clone()));
    come_to_front(&window, &call.desktop, true, cx);
    if followed.is_none() {
        link.see_to(call.wish, cx);
    }
    link.tell_of_a_crash(cx);
    let mut generation: u64 = 1;
    activate_connection(&mut active, generation, &window, &loop_tx, cx);
    // Drop our strong handle to `MainWindow` so closing the OS window releases `Desk` immediately
    // and runs its `on_release` hook to persist final window state.
    drop(window);

    let mut current_mia = initial_mia;
    let mut current_active = Some(active);

    while let Ok(event) = loop_rx.recv().await {
        match event {
            LoopEvent::PresenceDone(done_gen, result) => {
                if done_gen == generation {
                    return result;
                }
            }
            LoopEvent::Switch(SwitchAction::RefreshEnvironments) => {
                if let Some(active) = &current_active
                    && let Some(window) = weak_window.upgrade()
                    && let Ok(reg) = remote::load_registry(&current_mia.data)
                {
                    active.link.environments.replace(reg.to_client());
                    in_window(&window, cx, |shown, cx| {
                        window.update(cx, |win, cx| win.note_environments(shown, cx));
                    });
                }
            }
            LoopEvent::Switch(SwitchAction::Switch(mut wanted)) => {
                // Coalesce back-to-back switch requests so the latest user choice always wins.
                loop {
                    while let Ok(queued) = loop_rx.try_recv() {
                        if let LoopEvent::Switch(SwitchAction::Switch(newer)) = queued {
                            wanted = newer;
                        }
                    }

                    generation += 1;
                    // Flush pending window memory (panes, drafts) onto the current service before
                    // tearing down the connection.
                    if let Some(window) = weak_window.upgrade()
                        && let Some(flush_task) = window.update(cx, |win, cx| win.flush_memory(cx))
                    {
                        await_with_cap(flush_task, FLUSH_CAP, cx).await;
                    }
                    // Let any in-flight debug click/fill reply finish settling (up to 3s) before
                    // closing the old connection; long-running browser_wait calls are excluded.
                    if let Some(active) = &current_active {
                        let drain_until = Instant::now() + Duration::from_secs(3);
                        while active.link.debug_busy.get() > 0 && Instant::now() < drain_until {
                            cx.background_executor()
                                .timer(Duration::from_millis(10))
                                .await;
                        }
                        cx.background_executor()
                            .timer(Duration::from_millis(30))
                            .await;
                    }
                    // Deterministically close old WebSocket/Unix socket, cancel follower tasks, and
                    // release any local debug socket without stopping a busy local service.
                    if let Some(old) = current_active.take() {
                        old.close();
                    }

                    let dialed = match dial_environment(
                        &current_mia,
                        &build,
                        wanted,
                        initial_desktop.clone(),
                        cx,
                    )
                    .await
                    {
                        Ok(dialed) => dialed,
                        Err(complaint) => {
                            // Never trap the user on a switch dial error: reconnect to Local if a
                            // remote failed to set up, otherwise report.
                            if wanted != EnvironmentTarget::Local {
                                let _ =
                                    remote::set_active(&current_mia.data, EnvironmentTarget::Local);
                                wanted = EnvironmentTarget::Local;
                                continue;
                            }
                            return Err(complaint);
                        }
                    };

                    // If another switch arrived while dialing (e.g. escaping a slow/dead remote),
                    // discard this connection and immediately honor the newest target.
                    let mut superseded = None;
                    while let Ok(queued) = loop_rx.try_recv() {
                        if let LoopEvent::Switch(SwitchAction::Switch(newer)) = queued {
                            superseded = Some(newer);
                        }
                    }
                    if let Some(newer) = superseded {
                        dialed.service.close();
                        wanted = newer;
                        continue;
                    }

                    let state = initial_workbench(&dialed.service).await?;
                    let Some(window) = weak_window.upgrade() else {
                        dialed.service.close();
                        return Ok(After::Nothing);
                    };
                    current_mia = dialed.mia.clone();
                    let (new_link, mut new_active) = build_link(dialed, &build, &loop_tx);
                    new_link.window.replace(Some(weak_window.clone()));
                    in_window(&window, cx, |shown, cx| {
                        window.update(cx, |win, cx| {
                            win.reconnect(state, Behind(new_link.clone()), shown, cx);
                        });
                    });
                    new_link.tell_of_a_crash(cx);
                    activate_connection(&mut new_active, generation, &window, &loop_tx, cx);
                    current_active = Some(new_active);
                    break;
                }
            }
        }
    }
    Ok(After::Nothing)
}

async fn await_with_cap(task: Task<Result<(), Refused>>, cap: Duration, cx: &mut AsyncApp) {
    let (done_tx, done_rx) = async_channel::bounded::<()>(1);
    let done_timer = done_tx.clone();
    let _send = cx.spawn(async move |_| {
        let _ = task.await;
        let _ = done_tx.try_send(());
    });
    let _timer = cx.spawn(async move |cx| {
        cx.background_executor().timer(cap).await;
        let _ = done_timer.try_send(());
    });
    let _ = done_rx.recv().await;
}

async fn initial_workbench(
    service: &Service,
) -> Result<Result<Arc<Workbench>, Trouble>, Complaint> {
    if matches!(service.current_presence(), Presence::Here) {
        service.workbench().next().await.ok_or_else(|| {
            Complaint::other(mia_language::Language::of_system().mia_has_just_ended())
        })
    } else {
        Ok(Ok(Arc::new(Workbench::default())))
    }
}

async fn dial_environment(
    mia: &Mia,
    build: &Build,
    wanted: EnvironmentTarget,
    desktop: Desktop,
    cx: &mut AsyncApp,
) -> Result<Dialed, Complaint> {
    let mia = mia.clone();
    let build = build.clone();
    cx.background_spawn(async move {
        let registry = remote::load_registry(&mia.data)?;
        let environments = registry.to_client();
        let remote_target = match wanted {
            EnvironmentTarget::Local => None,
            EnvironmentTarget::Remote(id) => {
                registry.remotes.iter().find(|r| r.device_id == id).cloned()
            }
        };
        let (say, words) = async_channel::unbounded();
        let (debug_tx, debug_rx) = async_channel::unbounded();
        let (notice_tx, notice_rx) = async_channel::unbounded();
        let stops_again = Arc::new(AtomicBool::new(false));
        let is_again = stops_again.clone();
        let hear = move |word, reply| {
            if let Ok(word) = serde_json::from_value(word) {
                let _ = say.try_send((word, reply));
            }
        };
        if let Some(target) = remote_target.clone() {
            let (debugging, pending_debug_tx) = if mia.is_debugged {
                // Give an idle local service a brief moment to exit and release debug.sock.
                // If a busy or slow-exiting local service still owns it, retry asynchronously so
                // switching never blocks and debug.sock is claimed as soon as it becomes free.
                let wait_until = Instant::now() + Duration::from_millis(400);
                while Debugging::is_open(&mia.run) && Instant::now() < wait_until {
                    thread::sleep(Duration::from_millis(20));
                }
                let tx = debug_tx.clone();
                match Debugging::open(&mia.run, &mia.data, move |q, a| {
                    let _ = tx.try_send((q, a));
                }) {
                    Ok(debugging) => (Some(debugging), None),
                    Err(err) if err.kind() == io::ErrorKind::AddrInUse => (None, Some(debug_tx)),
                    Err(err) => return Err(err.into()),
                }
            } else {
                (None, None)
            };
            let noticeboard = Noticeboard::new(move |about, token| {
                let _ = notice_tx.try_send((about, token));
            })
            .ok();
            let service = open_remote_window(target, Arc::new(SystemKeyring), build, hear)
                .map_err(|e| Complaint::other(e.to_string()))?;
            return Ok(Dialed {
                service,
                mia,
                remote_target,
                environments,
                stops_again,
                debugging,
                pending_debug_tx,
                noticeboard,
                words,
                debug_rx,
                notice_rx,
            });
        }
        let caller = match mia_link::call(&mia.run, &build)? {
            Called::Service(caller) => caller,
            Called::Nobody | Called::Other(_) => {
                // Starting a fresh local service for this window: tell it a window is opening so
                // opening the connection immediately clears the startup grace period.
                let caller = reach(&mia, &build)?;
                let show = Call {
                    wish: Wish::Show { folder: None },
                    desktop,
                };
                if let Ok(word) = serde_json::to_value(&show) {
                    let _ = caller.ask(word);
                }
                reach(&mia, &build)?
            }
        };
        // Preserve debug mode across local/remote switches and when somebody else started it.
        let is_debugged = mia.is_debugged || Debugging::is_open(&mia.run);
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
            crate::start_service(&itself)
        };
        let service = caller.open_window(revive, hear)?;
        Ok(Dialed {
            service,
            mia,
            remote_target: None,
            environments,
            stops_again,
            debugging: None,
            pending_debug_tx: None,
            noticeboard: None,
            words,
            debug_rx,
            notice_rx,
        })
    })
    .await
}

fn build_link(
    dialed: Dialed,
    build: &Build,
    loop_tx: &Sender<LoopEvent>,
) -> (Rc<Link>, ActiveConnection) {
    let Dialed {
        service,
        mia,
        remote_target,
        environments,
        stops_again,
        debugging,
        pending_debug_tx,
        noticeboard,
        words,
        debug_rx,
        notice_rx,
    } = dialed;
    let link = Rc::new(Link {
        service,
        mia,
        build: build.clone(),
        remote_target,
        environments: RefCell::new(environments),
        waiting: Cell::new(0),
        debug_busy: Cell::new(0),
        loop_tx: loop_tx.clone(),
        noticeboard: RefCell::new(noticeboard),
        is_lost: Cell::new(false),
        stops_again,
        window: RefCell::default(),
        pending_receivers: RefCell::new(Some((words, debug_rx, notice_rx))),
    });
    let active = ActiveConnection {
        link: link.clone(),
        tasks: Vec::new(),
        _activation: None,
        debugging: Rc::new(RefCell::new(debugging)),
        pending_debug_tx,
        closed: Arc::new(AtomicBool::new(false)),
    };
    (link, active)
}

fn activate_connection(
    active: &mut ActiveConnection,
    generation: u64,
    window: &Entity<MainWindow>,
    loop_tx: &Sender<LoopEvent>,
    cx: &mut AsyncApp,
) {
    let Some((words, debug_rx, notice_rx)) = active.link.pending_receivers.borrow_mut().take()
    else {
        return;
    };
    let (tasks, activation) = active.link.follow(words, debug_rx, notice_rx, window, cx);
    active.tasks.extend(tasks);
    active._activation = activation;

    if let Some(debug_tx) = active.pending_debug_tx.take() {
        let run = active.link.mia.run.clone();
        let data = active.link.mia.data.clone();
        let slot = active.debugging.clone();
        let closed = active.closed.clone();
        active.tasks.push(cx.spawn(async move |cx| {
            while !closed.load(Relaxed) {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if closed.load(Relaxed) {
                    break;
                }
                let (run, data, tx, closed_bg) =
                    (run.clone(), data.clone(), debug_tx.clone(), closed.clone());
                let opened = cx
                    .background_spawn(async move {
                        if closed_bg.load(Relaxed) {
                            return Err(io::Error::from(io::ErrorKind::Interrupted));
                        }
                        Debugging::open(&run, &data, move |q, a| {
                            let _ = tx.try_send((q, a));
                        })
                    })
                    .await;
                match opened {
                    Ok(debugging) if !closed.load(Relaxed) => {
                        *slot.borrow_mut() = Some(debugging);
                        break;
                    }
                    Ok(_) => break,
                    Err(err) if err.kind() == io::ErrorKind::AddrInUse => continue,
                    Err(_) => break,
                }
            }
        }));
    }

    let link = active.link.clone();
    let loop_tx = loop_tx.clone();
    active.tasks.push(cx.spawn(async move |cx| {
        let outcome = link.last(cx).await;
        let _ = loop_tx.try_send(LoopEvent::PresenceDone(generation, outcome));
    }));
}

type PendingReceivers = (
    Receiver<(Word, Reply)>,
    Receiver<(DebugQuestion, Responder<ToolResult>)>,
    Receiver<(Option<Matter>, Option<String>)>,
);

/// The window and the service behind it.
struct Link {
    service: Service,
    mia: Mia,
    build: Build,
    remote_target: Option<StoredTarget>,
    environments: RefCell<ClientEnvironments>,
    waiting: Cell<usize>,
    debug_busy: Cell<usize>,
    loop_tx: Sender<LoopEvent>,
    noticeboard: RefCell<Option<Noticeboard>>,
    /// The service is gone and could not be started again.
    is_lost: Cell<bool>,
    /// That was not even tried, because it has been started again just before.
    stops_again: Arc<AtomicBool>,
    window: RefCell<Option<WeakEntity<MainWindow>>>,
    pending_receivers: RefCell<Option<PendingReceivers>>,
}

impl Link {
    /// Keeps the window up to date and does there what the service says. Returns all spawned
    /// tasks and the activation subscription so switching environments cancels them cleanly.
    fn follow(
        self: &Rc<Self>,
        words: Receiver<(Word, Reply)>,
        debug_rx: Receiver<(DebugQuestion, Responder<ToolResult>)>,
        notice_rx: Receiver<(Option<Matter>, Option<String>)>,
        window: &Entity<MainWindow>,
        cx: &mut AsyncApp,
    ) -> (Vec<Task<()>>, Option<Subscription>) {
        self.tell_who_looks(cx);
        let mut activation = None;
        let link = self.clone();
        in_window(window, cx, |shown, cx| {
            let sub = window.update(cx, |_, cx| {
                cx.observe_window_activation(shown, move |_, shown, _| {
                    link.say_who_looks(shown);
                })
            });
            activation = Some(sub);
        });

        let mut tasks = Vec::new();
        let (link, mut news) = (self.clone(), self.service.workbench());
        tasks.push(cx.spawn(async move |cx| {
            while let Some(state) = news.next().await {
                link.with_window(cx, |window, cx| window.show(state, cx));
            }
        }));
        let (link, mut waiting) = (self.clone(), self.service.waiting());
        tasks.push(cx.spawn(async move |cx| {
            while let Some(count) = waiting.next().await {
                link.waiting.set(count);
                link.with_window(cx, |window, cx| window.note_waiting(cx));
            }
        }));
        let link = self.clone();
        tasks.push(cx.spawn(async move |cx| {
            while let Ok((about, token)) = notice_rx.recv().await {
                if let Some(window) = link.window() {
                    let desktop = Desktop::here().with_token(token);
                    come_to_front(&window, &desktop, false, cx);
                }
                link.see_to(Wish::Follow(about), cx);
            }
        }));
        let link = self.clone();
        let mut local_desk = None;
        tasks.push(cx.spawn(async move |cx| {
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
                let counts = !is_wait_question(&question);
                if counts {
                    busy.debug_busy.set(busy.debug_busy.get() + 1);
                }
                cx.spawn(async move |cx| {
                    let result = desk.answer(question, cx).await;
                    let _ = answer.send(result.unwrap_or_else(ToolResult::error));
                    if counts {
                        busy.debug_busy.set(busy.debug_busy.get().saturating_sub(1));
                    }
                })
                .detach();
            }
        }));
        let link = self.clone();
        let mut debugged = None;
        tasks.push(cx.spawn(async move |cx| {
            while let Ok((word, reply)) = words.recv().await {
                match word {
                    Word::Close => {
                        if link.remote_target.is_none()
                            && let Some(window) = link.window()
                        {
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
                        if let Some(board) = link.noticeboard.borrow().as_ref() {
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
                        let counts = !is_wait_question(&question);
                        if counts {
                            busy.debug_busy.set(busy.debug_busy.get() + 1);
                        }
                        // One may wait for what another one does.
                        cx.spawn(async move |cx| {
                            let result = desk.answer(question, cx).await;
                            let result = result.unwrap_or_else(ToolResult::error);
                            reply.send(
                                serde_json::to_value(result).expect("a result is plain data"),
                            );
                            if counts {
                                busy.debug_busy.set(busy.debug_busy.get().saturating_sub(1));
                            }
                        })
                        .detach();
                    }
                }
            }
        }));
        (tasks, activation)
    }

    /// Says in the window when the service is gone and when it is back. Returns what is left to
    /// do when the window has to close because of the service.
    async fn last(self: &Rc<Self>, cx: &mut AsyncApp) -> Result<After, Complaint> {
        let mut presence = self.service.presence();
        let mut was_gone = false;
        while let Some(presence) = presence.next().await {
            self.is_lost.set(matches!(
                presence,
                Presence::Failed(_) | Presence::ConnectFailed(_)
            ));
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
                Presence::ConnectFailed(error) => {
                    was_gone = true;
                    Some(Away::RemoteLost(error))
                }
                Presence::Replaced(_) if self.remote_target.is_none() => {
                    return Ok(After::StartAgain);
                }
                Presence::Replaced(_) => {
                    was_gone = true;
                    Some(Away::Returning)
                }
                Presence::Ended if self.remote_target.is_none() => break,
                Presence::Ended => {
                    was_gone = true;
                    Some(Away::Returning)
                }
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
        let envs = self.0.environments.borrow();
        if let Some(live) = envs
            .remotes
            .iter()
            .find(|r| r.device_id == target.device_id)
        {
            return Some(live.clone());
        }
        Some(target.line())
    }

    fn environments(&self) -> ClientEnvironments {
        self.0.environments.borrow().clone()
    }

    fn default_device_name(&self) -> String {
        remote::default_device_name()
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
    ) -> Task<Result<RemoteLine, ConnectError>> {
        let name = if device_name.trim().is_empty() {
            remote::default_device_name()
        } else {
            device_name.trim().to_owned()
        };
        let code = code.trim().to_owned();
        let data = self.0.mia.data.clone();
        let build = self.0.build.clone();
        let loop_tx = self.0.loop_tx.clone();
        let paired = cx.background_spawn(async move {
            let (target, _caller) = pair_device(&code, &name, &SystemKeyring, &build)?;
            let line = target.line();
            remote::add_and_activate(&data, target, &SystemKeyring)
                .map_err(|e| ConnectError::Unreachable(e.to_string()))?;
            Ok::<_, ConnectError>(line)
        });
        cx.spawn(async move |_| {
            let line = paired.await?;
            let _ = loop_tx.try_send(LoopEvent::Switch(SwitchAction::Switch(
                EnvironmentTarget::Remote(line.device_id),
            )));
            Ok(line)
        })
    }

    fn switch_environment(
        &self,
        target: EnvironmentTarget,
        cx: &mut App,
    ) -> Task<Result<(), Refused>> {
        let data = self.0.mia.data.clone();
        let loop_tx = self.0.loop_tx.clone();
        let updated = cx.background_spawn(async move {
            remote::set_active(&data, target).map_err(|e| Refused::NotWritten(e.to_string()))
        });
        cx.spawn(async move |_| {
            updated.await?;
            let _ = loop_tx.try_send(LoopEvent::Switch(SwitchAction::Switch(target)));
            Ok(())
        })
    }

    fn rename_environment(
        &self,
        device: DeviceId,
        name: String,
        cx: &mut App,
    ) -> Task<Result<(), Refused>> {
        let data = self.0.mia.data.clone();
        let loop_tx = self.0.loop_tx.clone();
        let updated = cx.background_spawn(async move {
            remote::rename_remote(&data, device, &name)
                .map_err(|e| Refused::NotWritten(e.to_string()))
        });
        cx.spawn(async move |_| {
            updated.await?;
            let _ = loop_tx.try_send(LoopEvent::Switch(SwitchAction::RefreshEnvironments));
            Ok(())
        })
    }

    fn forget_environment(&self, device: DeviceId, cx: &mut App) -> Task<Result<(), Refused>> {
        let data = self.0.mia.data.clone();
        let loop_tx = self.0.loop_tx.clone();
        let removed = cx.background_spawn(async move {
            remote::remove_remote(&data, device, &SystemKeyring)
                .map_err(|e| Refused::NotWritten(e.to_string()))
        });
        cx.spawn(async move |_| {
            let (_reg, was_active) = removed.await?;
            let action = match was_active {
                true => SwitchAction::Switch(EnvironmentTarget::Local),
                false => SwitchAction::RefreshEnvironments,
            };
            let _ = loop_tx.try_send(LoopEvent::Switch(action));
            Ok(())
        })
    }

    fn list_files(
        &self,
        project: ProjectId,
        session: Option<SessionId>,
        cx: &mut App,
    ) -> Task<Result<Vec<String>, Refused>> {
        let listed = self.0.service.list_files(project, session);
        cx.spawn(async move |_| listed.get().await)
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

    /// The service has the same ones, so it does not have to be asked.
    fn agents(&self, settings: &AgentSettings) -> Vec<Profile> {
        let custom = settings.custom.iter().cloned().map(mia_agents::custom);
        let agents = mia_agents::agents().into_iter().chain(custom);
        agents.map(|agent| agent.profile()).collect()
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

    fn project_files(
        &self,
        project: ProjectId,
        cx: &mut App,
    ) -> Task<Result<BTreeMap<BotFile, Written>, Refused>> {
        let files = self.0.service.project_files(project);
        cx.spawn(async move |_| Ok(files.get().await?.into_iter().collect()))
    }

    fn search_memory(
        &self,
        query: mia_domain::MemoryQuery,
        cx: &mut App,
    ) -> Task<Result<Vec<mia_domain::MemoryHit>, Refused>> {
        let hits = self.0.service.search_memory(query);
        cx.spawn(async move |_| hits.get().await)
    }

    fn list_memory(
        &self,
        filter: mia_domain::MemoryFilter,
        cx: &mut App,
    ) -> Task<Result<Vec<mia_domain::MemoryRecord>, Refused>> {
        let records = self.0.service.list_memory(filter);
        cx.spawn(async move |_| records.get().await)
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
#[cfg(unix)]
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

#[cfg(windows)]
fn come_to_front(window: &Entity<MainWindow>, _desktop: &Desktop, is_new: bool, cx: &mut AsyncApp) {
    if !is_new {
        in_window(window, cx, |window, _| window.activate_window());
    }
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
#[cfg(unix)]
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

fn is_wait_question(question: &DebugQuestion) -> bool {
    matches!(
        question.clone().read(),
        Ok(DebugCall::Page(PageCall::BrowserWait { .. }))
    )
}
