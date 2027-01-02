use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    future::pending,
    io, mem,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, Weak,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};
#[cfg(unix)]
use std::{
    fs::Permissions,
    os::unix::{
        fs::PermissionsExt as _,
        net::{UnixListener, UnixStream},
    },
};
#[cfg(windows)]
use std::{
    io::Read as _,
    net::{TcpListener, TcpStream},
};

use jiff::Timestamp;
use mia_browser::{Browser, Event, Events, PageId, Size, View};
use mia_domain::{Command, Refused, Secret, Trouble, Workbench};
use mia_engine::Engine;
use mia_news::{Answer, Follower, News};
use mia_terminal::{Relay, Terminal};
#[cfg(windows)]
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::Serialize;
use serde_json::Value;
#[cfg(windows)]
use subtle::ConstantTimeEq as _;
use tungstenite::protocol::Role;
use uuid::Uuid;

#[cfg(windows)]
use crate::carrier::LocalTcp;
#[cfg(unix)]
use crate::carrier::of_this_user;
use crate::{
    Build, End, Reply,
    carrier::Carrier,
    download::Download,
    edits::Edits,
    errands::{Errand, Errands, either},
    frames::{Frame, Frames, Number, Voice},
    meeting::{Purpose, greet, hear, socket},
    pages::{SharedMemory, easel},
    questions::{
        Ask, AskBrowser, Browsed, GiveSecret, Question, Remark, SecretFrame, Seen, SessionNews,
        TerminalNews,
    },
};

/// The windows of the service, and whoever else speaks to it. Dropping this hangs up on them.
pub struct Windows(Arc<Shared>);

/// A weak handle through which connections from other devices enter [`Windows`] while it lives.
#[derive(Clone)]
pub struct Doorway(Weak<Shared>);

impl Doorway {
    /// Serves a caller from another device that has already opened WebSocket frames, proved who
    /// it is and understands this end.
    pub(crate) fn serve_authenticated(
        &self,
        carrier: Arc<dyn Carrier>,
        voice: Arc<Voice>,
        frames: Frames,
    ) -> io::Result<()> {
        let Some(shared) = self.0.upgrade() else {
            return Ok(());
        };
        let id = shared.next.fetch_add(1, Ordering::Relaxed);
        {
            let mut callers = shared.callers();
            if callers.closed {
                return Ok(());
            }
            callers.carriers.insert(id, carrier);
        }
        let outcome = shared.serve_met(id, true, voice, frames);
        shared.callers().carriers.remove(&id);
        shared.left.notify_all();
        outcome
    }
}

/// Tells the windows of one service apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(u64);

/// What the service hears, except for what its engine answers.
pub enum Heard {
    Opened(WindowId),
    /// It is no longer among those that are [open](Windows::open).
    Closed(WindowId),
    /// `from` is `None` for a program that is no window.
    Word {
        from: Option<WindowId>,
        word: Value,
        reply: Reply,
    },
    /// The user wants mia to try its data once more. [`Windows::show`] says what has come of it.
    Retry,
    End(End),
}

/// The engine, or why there is none.
type State = Result<Arc<Engine>, Trouble>;

/// The terminals that a window follows, by the names they have for it.
type Terminals = Arc<Mutex<BTreeMap<Uuid, Arc<Terminal>>>>;

/// Outcomes of recent `DoOnce` commands so replayed ones are not done twice.
type DoneCommands = Arc<Mutex<VecDeque<(Uuid, Result<(), Refused>)>>>;

struct Shared {
    build: Build,
    socket: PathBuf,
    #[cfg(windows)]
    poke_port: u16,
    hear: Box<dyn Fn(Heard) + Send + Sync>,
    /// `None` until it is known. Nobody keeps the engine beyond the lock.
    shown: RwLock<Option<State>>,
    callers: Mutex<Callers>,
    /// Rings when one of the callers has gone.
    left: Condvar,
    next: AtomicU64,
    download: Download,
    done_commands: DoneCommands,
}

#[derive(Default)]
struct Callers {
    /// Nobody is let in any more.
    closed: bool,
    /// Everyone there is, to hang up on.
    carriers: BTreeMap<u64, Arc<dyn Carrier>>,
    /// Those of them that have said what they want.
    known: BTreeMap<u64, Arc<Caller>>,
}

struct Caller {
    id: u64,
    is_window: bool,
    voice: Arc<Voice>,
    errands: Errands,
    /// The numbers under which it follows the workbench.
    workbench: Mutex<Vec<Number>>,
    terminals: Terminals,
    /// Where the replies go to what it was asked.
    asked: Mutex<BTreeMap<Number, async_channel::Sender<Result<Value, Refused>>>>,
}

/// How long windows may take to hear the goodbye.
const PARTING: Duration = Duration::from_secs(2);

impl Windows {
    /// Listens in `run`, a folder of the user's alone. A socket that is there already is taken
    /// away, so the caller has made sure that no other service uses the folder.
    ///
    /// `hear` is called on many threads and must not block.
    #[cfg(unix)]
    pub fn admit(
        run: &Path,
        build: Build,
        hear: impl Fn(Heard) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let socket = socket(run);
        if let Err(error) = fs::remove_file(&socket)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        let listener = UnixListener::bind(&socket)?;
        fs::set_permissions(&socket, Permissions::from_mode(0o600))?;
        let shared = Arc::new(Shared {
            build,
            socket,
            hear: Box::new(hear),
            shown: RwLock::default(),
            callers: Mutex::default(),
            left: Condvar::new(),
            next: AtomicU64::new(1),
            download: Download::default(),
            done_commands: Arc::default(),
        });
        thread::Builder::new().name("windows".into()).spawn({
            let shared = shared.clone();
            move || shared.accept(&listener)
        })?;
        Ok(Self(shared))
    }

    #[cfg(windows)]
    pub fn admit(
        run: &Path,
        build: Build,
        hear: impl Fn(Heard) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        fs::create_dir_all(run)?;
        let socket = socket(run);
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let poke_port = listener.local_addr()?.port();
        let mut cookie = [0_u8; 32];
        SystemRandom::new()
            .fill(&mut cookie)
            .map_err(|_| io::Error::other("cannot draw random cookie"))?;
        let tmp = run.join(".window.sock.tmp");
        fs::write(
            &tmp,
            format!("{poke_port} {}\n", crate::remote::hex_encode(&cookie)),
        )?;
        let _ = fs::remove_file(&socket);
        fs::rename(&tmp, &socket)?;
        let shared = Arc::new(Shared {
            build,
            socket,
            poke_port,
            hear: Box::new(hear),
            shown: RwLock::default(),
            callers: Mutex::default(),
            left: Condvar::new(),
            next: AtomicU64::new(1),
            download: Download::default(),
            done_commands: Arc::default(),
        });
        thread::Builder::new().name("windows".into()).spawn({
            let shared = shared.clone();
            move || shared.accept(&listener, cookie)
        })?;
        Ok(Self(shared))
    }

    /// Lets in a connection that has come from elsewhere.
    pub fn let_in(&self, carrier: Arc<dyn Carrier>) -> io::Result<()> {
        self.0.let_in(carrier).map(drop)
    }

    /// A handle for [`crate::RemoteDoor`] that does not keep [`Windows`] open past its drop.
    pub fn doorway(&self) -> Doorway {
        Doorway(Arc::downgrade(&self.0))
    }

    /// What windows see from now on. Until the first time they wait. When this returns, nothing
    /// here has the engine that was shown before.
    pub fn show(&self, shown: Result<Arc<Engine>, Trouble>) {
        let old = {
            let mut known = self.0.shown.write().unwrap_or_else(PoisonError::into_inner);
            let old = known.replace(shown);
            for caller in self.0.callers().known.values() {
                for number in &*lock(&caller.workbench) {
                    caller.follow_workbench(*number, known.as_ref());
                }
            }
            old
        };
        // If nobody else has it, it ends here, which can take a while.
        drop(old);
    }

    /// The windows that are open, the oldest first.
    pub fn open(&self) -> Vec<WindowId> {
        let callers = self.0.callers();
        let windows = callers.known.iter().filter(|(_, caller)| caller.is_window);
        windows.map(|(id, _)| WindowId(*id)).collect()
    }

    /// The open windows that sit on another computer, oldest first.
    pub fn open_remote(&self) -> Vec<WindowId> {
        let callers = self.0.callers();
        let windows = callers
            .known
            .iter()
            .filter(|(_, caller)| caller.is_window && !caller.voice.may_share());
        windows.map(|(id, _)| WindowId(*id)).collect()
    }

    /// Says something to a window. Whoever does not need the reply can drop it.
    pub fn ask(&self, window: WindowId, word: Value) -> Answer<Value> {
        let (sender, answer) = Answer::later();
        let caller = self.0.callers().known.get(&window.0).cloned();
        let Some(caller) = caller else {
            return Err(Refused::OutOfReach).into();
        };
        let number = self.0.next.fetch_add(1, Ordering::Relaxed);
        lock(&caller.asked).insert(number, sender);
        let remark = Remark::Word {
            word: number,
            said: word,
        };
        caller.errands.say(frame(0, &remark));
        answer
    }

    /// Says what has come up to now, lets all windows know that this end is meant, and hangs up.
    ///
    /// When this returns, nothing here has the engine any more and `hear` is not called again, so
    /// it must not be called from there.
    pub fn goodbye(self) {
        self.0.close(true);
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        self.0.close(false);
    }
}

impl Shared {
    fn callers(&self) -> MutexGuard<'_, Callers> {
        lock(&self.callers)
    }

    fn close(&self, with_goodbye: bool) {
        if mem::replace(&mut self.callers().closed, true) {
            return;
        }
        // Wakes the thread that listens, which then sees that it is over. Whoever is hung up on
        // may start another service at once, so all this comes before.
        #[cfg(unix)]
        {
            let _ = UnixStream::connect(&self.socket);
            let _ = fs::remove_file(&self.socket);
        }
        #[cfg(windows)]
        {
            let _ = fs::remove_file(&self.socket);
            let _ = TcpStream::connect(("127.0.0.1", self.poke_port));
        }
        {
            let callers = self.callers();
            let goodbye = callers.known.values().filter(|_| with_goodbye);
            goodbye.for_each(|it| it.errands.leave(frame(0, &Remark::Goodbye)));
            for (id, carrier) in &callers.carriers {
                if !with_goodbye || !callers.known.contains_key(id) {
                    carrier.hang_up();
                }
            }
        }

        let is_someone_there = |callers: &mut Callers| !callers.carriers.is_empty();
        let callers = self.callers();
        let waited = self
            .left
            .wait_timeout_while(callers, PARTING, is_someone_there);
        let (callers, _) = waited.unwrap_or_else(PoisonError::into_inner);
        for carrier in callers.carriers.values() {
            carrier.hang_up();
        }
        drop(self.left.wait_while(callers, is_someone_there));
        let shown = self
            .shown
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(shown);
    }

    #[cfg(unix)]
    fn accept(self: Arc<Self>, listener: &UnixListener) {
        for stream in listener.incoming() {
            let served = stream.and_then(|stream| {
                let Ok(carrier) = of_this_user(stream) else {
                    return Ok(true);
                };
                self.let_in(carrier)
            });
            match served {
                Ok(true) => {}
                Ok(false) => return,
                // Out of files or threads. Trying again at once would only spin.
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    #[cfg(windows)]
    fn accept(self: Arc<Self>, listener: &TcpListener, cookie: [u8; 32]) {
        for stream in listener.incoming() {
            if self.callers().closed {
                return;
            }
            match stream.and_then(|stream| self.let_in_local_tcp(stream, cookie)) {
                Ok(true) => {}
                Ok(false) => return,
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    #[cfg(windows)]
    fn let_in_local_tcp(
        self: &Arc<Self>,
        mut stream: TcpStream,
        expected: [u8; 32],
    ) -> io::Result<bool> {
        let _ = stream.set_nodelay(true);
        let carrier: Arc<dyn Carrier> = Arc::new(LocalTcp(stream.try_clone()?));
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut callers = self.callers();
        if callers.closed {
            return Ok(false);
        }
        callers.carriers.insert(id, carrier.clone());
        drop(callers);
        let shared = self.clone();
        let thread = thread::Builder::new().name("caller".into());
        let spawned = thread.spawn(move || {
            let admitted = stream
                .set_read_timeout(Some(crate::frames::MEETING))
                .and_then(|()| {
                    let mut given = [0_u8; 32];
                    stream.read_exact(&mut given)?;
                    Ok(bool::from(given.ct_eq(&expected)))
                });
            if matches!(admitted, Ok(true)) {
                let _ = shared.serve(id, carrier);
            } else {
                carrier.hang_up();
            }
            shared.callers().carriers.remove(&id);
            shared.left.notify_all();
        });
        if spawned.is_err() {
            self.callers().carriers.remove(&id);
        }
        spawned.map(|_| true)
    }

    fn let_in(self: &Arc<Self>, carrier: Arc<dyn Carrier>) -> io::Result<bool> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut callers = self.callers();
        if callers.closed {
            return Ok(false);
        }
        callers.carriers.insert(id, carrier.clone());
        drop(callers);
        let shared = self.clone();
        let thread = thread::Builder::new().name("caller".into());
        let spawned = thread.spawn(move || {
            // Whatever was wrong, there is nobody left to tell.
            let _ = shared.serve(id, carrier);
            shared.callers().carriers.remove(&id);
            shared.left.notify_all();
        });
        if spawned.is_err() {
            self.callers().carriers.remove(&id);
        }
        spawned.map(|_| true)
    }

    fn serve(&self, id: u64, carrier: Arc<dyn Carrier>) -> io::Result<()> {
        let (build, voice, frames) = greet(carrier, Role::Server, &self.build)?;
        let is_understood = match voice.may_share() {
            true => build == self.build,
            false => build.version() == self.build.version(),
        };
        self.serve_met(id, is_understood, voice, frames)
    }

    fn serve_met(
        &self,
        id: u64,
        is_understood: bool,
        voice: Arc<Voice>,
        mut frames: Frames,
    ) -> io::Result<()> {
        let is_window = match hear(&mut frames)? {
            Purpose::End(when) if voice.may_share() => {
                (self.hear)(Heard::End(when));
                return Ok(());
            }
            Purpose::End(_) => return Ok(()),
            _ if !is_understood => return Ok(()),
            Purpose::Window => true,
            Purpose::Control | Purpose::Word => false,
            Purpose::Page(page, size, memory) => {
                return self.show_page(page, size, memory, voice, frames);
            }
        };
        frames.settle()?;
        let caller = Arc::new(Caller {
            id,
            is_window,
            errands: Errands::new(voice.clone())?,
            voice,
            workbench: Mutex::default(),
            terminals: Arc::default(),
            asked: Mutex::default(),
        });
        {
            let mut callers = self.callers();
            if callers.closed {
                return Ok(());
            }
            callers.known.insert(id, caller.clone());
        }
        let window = is_window.then_some(WindowId(id));
        if let Some(window) = window {
            (self.hear)(Heard::Opened(window));
        }

        frames.answer_through({
            let caller = caller.clone();
            move |answer| caller.errands.pass_on(answer)
        });
        while let Ok((number, said)) = frames.next() {
            match SecretFrame::read(&said) {
                Some(Ok((give, secret))) => self.answer_secret(&caller, number, give, secret),
                Some(Err(())) => break,
                None => match serde_json::from_slice(&said) {
                    Ok(question) => self.answer(&caller, window, number, question),
                    Err(_) => break,
                },
            }
        }

        caller.voice.hang_up();
        self.callers().known.remove(&id);
        for (_, asked) in mem::take(&mut *lock(&caller.asked)) {
            let _ = asked.try_send(Err(Refused::Unknown));
        }
        if let Some(window) = window {
            (self.hear)(Heard::Closed(window));
        }
        Ok(())
    }

    /// Shows a page until the window has enough. If there is none, this hangs up.
    fn show_page(
        &self,
        page: PageId,
        size: Size,
        memory: Option<SharedMemory>,
        voice: Arc<Voice>,
        frames: Frames,
    ) -> io::Result<()> {
        let (events, browser) = match &*self.shown() {
            // Nothing is drawn unseen before there is a view.
            Some(Ok(engine)) => (
                engine.browser().subscribe(),
                Arc::downgrade(engine.browser()),
            ),
            _ => return Ok(()),
        };
        match wait_for_view(page, size, &browser, &events) {
            Some(view) => easel::show(page, view, events, memory, voice, frames),
            None => Ok(()),
        }
    }

    fn answer_secret(
        &self,
        caller: &Arc<Caller>,
        number: Number,
        give: GiveSecret,
        secret: Secret,
    ) {
        if !caller.voice.may_carry_secrets() {
            let refused = Err::<(), _>(Refused::NotEncrypted);
            return caller.errands.say(frame(number, &refused));
        }
        let shown = self.shown();
        let Some(Ok(engine)) = &*shown else {
            let refused = Err::<(), _>(Refused::OutOfReach);
            return caller.errands.say(frame(number, &refused));
        };
        let errand = match give {
            GiveSecret::Variable { agent, name } => {
                caller.once(number, engine.store_variable(agent, name, secret))
            }
        };
        caller.errands.begin(number, errand);
    }

    fn answer(
        &self,
        caller: &Arc<Caller>,
        window: Option<WindowId>,
        number: Number,
        question: Question,
    ) {
        match question {
            Question::Word(word) => {
                let to = caller.clone();
                let reply = Reply::new(move |reply| {
                    let reply = reply.ok_or(Refused::Quitting);
                    to.errands.say(frame(number, &reply));
                });
                (self.hear)(Heard::Word {
                    from: window,
                    word,
                    reply,
                });
            }
            Question::Reply { word, reply } => {
                if let Some(asked) = lock(&caller.asked).remove(&word) {
                    let _ = asked.try_send(reply.ok_or(Refused::Quitting));
                }
            }
            Question::Act(terminal, act) => {
                let terminal = lock(&caller.terminals).get(&terminal).cloned();
                // The user may have been faster than the news that it is another one.
                if let Some(terminal) = terminal {
                    terminal.act(act);
                }
            }
            Question::Enough => {
                lock(&caller.workbench).retain(|it| *it != number);
                self.download.leave((caller.id, number));
                caller.errands.drop(number);
            }
            Question::Workbench => {
                let shown = self.shown();
                lock(&caller.workbench).push(number);
                caller.follow_workbench(number, shown.as_ref());
            }
            Question::Engine(ask) => {
                let ask = *ask;
                let shown = self.shown();
                match &*shown {
                    Some(Ok(engine)) => {
                        let errand =
                            caller.ask(engine, &self.download, &self.done_commands, number, ask);
                        caller.errands.begin(number, errand);
                    }
                    Some(Err(_))
                        if matches!(
                            &ask,
                            Ask::Do(Command::Retry)
                                | Ask::DoOnce {
                                    command: Command::Retry,
                                    ..
                                }
                        ) =>
                    {
                        drop(shown);
                        (self.hear)(Heard::Retry);
                        caller.errands.say(frame(number, &Ok::<_, Refused>(())));
                    }
                    _ if matches!(ask, Ask::Session(_) | Ask::Browser(AskBrowser::Browsing)) => {
                        caller.errands.say(Frame::last(number));
                    }
                    _ => {
                        let refused = Err::<(), _>(Refused::OutOfReach);
                        caller.errands.say(frame(number, &refused));
                    }
                }
            }
        }
    }

    fn shown(&self) -> RwLockReadGuard<'_, Option<State>> {
        self.shown.read().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Caller {
    fn follow_workbench(&self, number: Number, shown: Option<&State>) {
        let voice = self.voice.clone();
        let errand: Errand = match shown {
            None => return,
            Some(Err(trouble)) => {
                let trouble = Seen::Trouble(trouble.clone());
                Box::pin(async move { voice.say(number, &trouble) })
            }
            Some(Ok(engine)) => {
                let mut news = engine.workbench();
                Box::pin(async move {
                    let mut known = None::<Arc<Workbench>>;
                    while let Some(now) = news.next().await {
                        let clock = Timestamp::now();
                        let state = match known {
                            None => Seen::Anew(clock, Edits::between(&Workbench::default(), &now)),
                            Some(known) => Seen::Changed(clock, Edits::between(&known, &now)),
                        };
                        voice.say(number, &state);
                        known = Some(now);
                    }
                })
            }
        };
        self.errands.begin(number, errand);
    }

    /// Asks the engine, and answers once that does.
    fn ask(
        &self,
        engine: &Engine,
        download: &Download,
        done_commands: &DoneCommands,
        number: Number,
        ask: Ask,
    ) -> Errand {
        let browser = engine.browser();
        let programs = browser.programs();
        match ask {
            Ask::Session(session) => {
                let (voice, news) = (self.voice.clone(), engine.session(session));
                Box::pin(tell_session(voice, number, news, self.terminals.clone()))
            }
            Ask::Review(worker) => self.follow(number, engine.review(worker)),
            Ask::Do(command) => self.once(number, engine.send(command)),
            Ask::DoOnce { id, command } => {
                self.do_once(engine, done_commands.clone(), number, id, command)
            }
            Ask::Compare { worker, file } => self.once(number, engine.compare(worker, file)),
            Ask::Loss(worker) => self.once(number, engine.loss(worker)),
            Ask::Earlier {
                session,
                before,
                limit,
            } => {
                let page = engine.earlier(session, before, limit);
                self.once(number, page)
            }
            Ask::Runs { automation, limit } => self.once(number, engine.runs(automation, limit)),
            Ask::Files(space) => {
                let (voice, files) = (self.voice.clone(), engine.files(space));
                Box::pin(async move {
                    // Not every key can be one in JSON.
                    let files = files
                        .get()
                        .await
                        .map(|files| files.into_iter().collect::<Vec<_>>());
                    voice.send(&answer(number, &files));
                })
            }
            Ask::ProjectFiles(project) => {
                let (voice, files) = (self.voice.clone(), engine.project_files(project));
                Box::pin(async move {
                    let files = files
                        .get()
                        .await
                        .map(|files| files.into_iter().collect::<Vec<_>>());
                    voice.send(&answer(number, &files));
                })
            }
            Ask::SearchMemory(query) => self.once(number, engine.search_memory(query)),
            Ask::ListMemory(filter) => self.once(number, engine.list_memory(filter)),
            Ask::Instructions(session) => self.once(number, engine.instructions(session)),
            Ask::Workflows(space) => self.once(number, engine.workflows(space)),
            Ask::KeepWorkflow {
                space,
                name,
                script,
            } => self.once(number, engine.keep_workflow(space, name, script)),
            Ask::KeepPicture {
                session,
                id,
                picture,
            } => self.once(number, engine.keep_picture(session, id, picture)),
            Ask::Picture { session, id } => self.once(number, engine.picture(session, id)),
            Ask::KeepFile {
                session,
                name,
                content,
            } => self.once(number, engine.keep_file(session, name, content)),
            Ask::ListFiles { project, session } => {
                self.once(number, engine.list_files(project, session))
            }
            Ask::ListFolder(path) => self.once(number, engine.list_folder(path)),
            Ask::Browser(AskBrowser::ReadDownload { session, path }) => {
                self.once(number, engine.read_download(session, path))
            }
            Ask::Browser(AskBrowser::Browsing) => {
                let (events, browser) = (browser.subscribe(), Arc::downgrade(browser));
                let voice = self.voice.clone();
                Box::pin(tell_browsing(voice, number, browser, events))
            }
            Ask::Browser(AskBrowser::OpenPage { session, address }) => {
                let (sender, answer) = Answer::later();
                let reply = move |page| drop(sender.try_send(Ok(page)));
                browser.open(session, address.as_deref(), reply);
                self.once(number, answer)
            }
            Ask::Browser(AskBrowser::ClosePage(page)) => {
                browser.close(page);
                self.once(number, Ok(()).into())
            }
            Ask::Browser(AskBrowser::HandBack(page)) => {
                browser.hand_back(page);
                self.once(number, Ok(()).into())
            }
            Ask::Browser(AskBrowser::BrowserProgram) => {
                self.once(number, Ok(programs.find()).into())
            }
            Ask::Browser(AskBrowser::NewerBrowser) => {
                let (sender, answer) = Answer::later();
                programs.check(move |newer| drop(sender.try_send(Ok(newer))));
                self.once(number, answer)
            }
            Ask::Browser(AskBrowser::DownloadBrowser) => {
                self.follow(number, download.follow((self.id, number), programs))
            }
            Ask::Agents => self.once(number, engine.agents()),
            Ask::Models(agent) => self.once(number, engine.models(agent)),
            Ask::Find(agent) => self.once(number, engine.find(agent)),
            Ask::DeleteVariable { agent, name } => {
                self.once(number, engine.delete_variable(agent, name))
            }
            Ask::Draft { helper, material } => self.once(number, engine.draft(helper, material)),
            Ask::DraftAboutChanges { worker, helper } => {
                self.once(number, engine.draft_about_changes(worker, helper))
            }
        }
    }

    fn once<T: Serialize + Send + 'static>(&self, number: Number, it: Answer<T>) -> Errand {
        let voice = self.voice.clone();
        Box::pin(async move { voice.send(&answer(number, &it.get().await)) })
    }

    fn do_once(
        &self,
        engine: &Engine,
        done: DoneCommands,
        number: Number,
        id: Uuid,
        command: Command,
    ) -> Errand {
        let voice = self.voice.clone();
        if let Some((_, previous)) = lock(&done).iter().find(|(seen, _)| *seen == id) {
            let previous = previous.clone();
            return Box::pin(async move { voice.send(&answer(number, &previous)) });
        }
        let it = engine.send(command);
        Box::pin(async move {
            let outcome = it.get().await;
            {
                let mut list = lock(&done);
                if !list.iter().any(|(seen, _)| *seen == id) {
                    if list.len() >= 256 {
                        list.pop_front();
                    }
                    list.push_back((id, outcome.clone()));
                }
            }
            voice.send(&answer(number, &outcome));
        })
    }

    fn follow<T: Serialize + Send + 'static>(
        &self,
        number: Number,
        mut news: Follower<Result<T, Refused>>,
    ) -> Errand {
        let voice = self.voice.clone();
        Box::pin(async move {
            while let Some(news) = news.next().await {
                voice.send(&answer(number, &news));
            }
            voice.send(&Frame::last(number));
        })
    }
}

/// Tells a window what is new in a session, and in the terminal it has at the time.
async fn tell_session(
    voice: Arc<Voice>,
    number: Number,
    mut news: Follower<News>,
    terminals: Terminals,
) {
    let mut are_first = true;
    let mut shown = None::<Shown>;
    loop {
        let in_terminal = async {
            match &shown {
                Some(it) => it.news(number).await,
                None => pending().await,
            }
        };
        let news = match either(news.next(), in_terminal).await {
            Ok(Some(news)) => news,
            Ok(None) => break,
            Err(frame) => {
                voice.send(&frame);
                continue;
            }
        };
        let is_same = match (&shown, &news.terminal) {
            (Some(shown), Some(terminal)) => Arc::ptr_eq(&shown.terminal, terminal),
            (shown, terminal) => shown.is_none() && terminal.is_none(),
        };
        if !is_same {
            shown = news.terminal.map(|it| Shown::new(it, terminals.clone()));
            if let Some(shown) = &shown {
                voice.send(&shown.news(number).await);
            }
        }
        let news = SessionNews {
            are_first: mem::take(&mut are_first),
            events: news.events,
            earlier: news.earlier,
            live: news.live,
            terminal: shown.as_ref().map(|it| it.name),
        };
        voice.say(number, &news);
    }
    voice.send(&Frame::last(number));
}

/// A terminal as long as a window follows it.
struct Shown {
    name: Uuid,
    terminal: Arc<Terminal>,
    relay: Relay,
    all: Terminals,
}

impl Shown {
    fn new(terminal: Arc<Terminal>, all: Terminals) -> Self {
        let (name, relay) = (Uuid::new_v4(), terminal.relay());
        lock(&all).insert(name, terminal.clone());
        Self {
            name,
            terminal,
            relay,
            all,
        }
    }

    async fn news(&self, number: Number) -> Frame {
        let news = TerminalNews {
            terminal: self.name,
            news: &self.relay.next().await,
        };
        news.frame(number)
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        lock(&self.all).remove(&self.name);
    }
}

/// A page is known a moment before it can be shown. `None` if it has gone.
fn wait_for_view(
    page: PageId,
    size: Size,
    browser: &Weak<Browser>,
    events: &Events,
) -> Option<View> {
    loop {
        let browser = browser.upgrade()?;
        if let Some(view) = browser.view(page, size) {
            return Some(view);
        }
        let pages = browser.all_pages();
        pages.values().flatten().find(|it| it.id == page)?;
        drop(browser);
        while !matches!(events.next_blocking()?, Event::Pages(_) | Event::Died) {}
    }
}

/// Tells which pages there are, and what happens in the browser.
async fn tell_browsing(voice: Arc<Voice>, number: Number, browser: Weak<Browser>, events: Events) {
    let mut known = None;
    let mut event = None;
    while let Some(browser) = browser.upgrade() {
        let pages = browser.all_pages();
        drop(browser);
        let is_new = known.as_ref() != Some(&pages);
        if is_new || event.is_some() {
            let news = match known {
                None => Browsed::Anew(pages.clone()),
                Some(_) => Browsed::Changed(event, is_new.then(|| pages.clone())),
            };
            // The name of a file may be no text. Then nobody can be told of it.
            if let Ok(frame) = Frame::new(number, &news) {
                voice.send(&frame);
            }
            known = Some(pages);
        }
        event = loop {
            match events.next().await {
                Some(Event::Drawn(_)) => {}
                Some(Event::Pages(_)) => break None,
                Some(event) => break Some(event),
                None => return voice.send(&Frame::last(number)),
            }
        };
    }
    voice.send(&Frame::last(number));
}

/// An answer can have the name of a file in it that is no text. Then that is the answer.
fn answer(number: Number, answer: &Result<impl Serialize, Refused>) -> Frame {
    Frame::new(number, answer)
        .unwrap_or_else(|_| frame(number, &Err::<(), _>(Refused::NameNotText)))
}

fn frame(number: Number, said: &impl Serialize) -> Frame {
    Frame::new(number, said).expect("this is plain data")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
