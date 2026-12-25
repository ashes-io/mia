//! From the start of the service to its end. Windows come and go; the service goes on without
//! them for as long as there is something to do.

use std::{
    env,
    fs::{File, TryLockError},
    io, mem,
    ops::ControlFlow::{self, Break, Continue},
    process::Stdio,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use mia_bridge::{DebugCall, DebugQuestion, Debugging, Responder, ToolResult};
use mia_browser::Browser;
use mia_domain::{DataError, Matter, ProjectCommand, Trouble, Workbench};
use mia_engine::{Engine, StartError, World};
use mia_language::Language;
use mia_link::{Build, Called, End, Heard, RemoteDoor, Reply, WindowId, Windows};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Call, Desktop, Mia, Reaction, Request, Wish, Word, crash, debug::Witness, ending,
    noticeboard::Noticeboard, notices::Notices, start, tray::Tray,
};

/// How long the engine may take to end its agents.
const LIMIT: Duration = Duration::from_secs(10);

/// How long a window may take from the wish for it until it is there. For so long the service
/// stays, and nobody else is told to open one.
const OPENING: Duration = Duration::from_secs(20);

/// How long windows may take to close when mia ends.
const CLOSING: Duration = Duration::from_secs(2);

/// Everything that happens to the service, one thing after the other.
enum Happening {
    Window(Heard),
    News(Arc<Workbench>),
    /// Someone has used the icon in the tray.
    Tray(Wish, Option<String>),
    /// Someone has clicked on a notice that leads there.
    Notice(Option<Matter>, Option<String>),
    /// Whoever debugs mia wants something of its window.
    Debug(DebugQuestion, Responder<ToolResult>),
    /// The system or the end of the user's session wants mia to end.
    End,
    /// The engine has come upon a mistake of its own.
    EngineGone,
}

/// Why the service ends.
#[derive(Debug)]
enum Reason {
    /// The user, the system or having nothing to do. The windows close.
    Meant,
    /// Another mia takes over. The windows look for it.
    MakesRoom,
    /// Something is wrong with it. The windows start it again.
    Broken,
}

/// Runs the service until the user, the system or the end of the user's session ends it, or until
/// it has nothing to do. Returns at once if there is another one for this data.
///
/// `silent` is the user's login shell, if that has not told its environment.
pub fn run(mia: Mia, silent: Option<String>) -> io::Result<()> {
    mia_store::create_folder(&mia.run)?;
    let build = Build::of_this_program()?;
    let Some(_lock) = claim(&mia, &build)? else {
        return Ok(());
    };
    crash::watch(&mia.data);
    let (happens, happenings) = mpsc::channel();
    let end = happens.clone();
    ending::watch(move || {
        let _ = end.send(Happening::End);
    })?;
    let debugging = mia.is_debugged.then(|| debugging(&mia, &happens));
    let _debugging = debugging.transpose()?;
    let hear = happens.clone();
    let windows = Windows::admit(&mia.run, build.clone(), move |heard| {
        let _ = hear.send(Happening::Window(heard));
    })?;
    let remote = RemoteDoor::open(&mia.data.join("remote"), build, windows.doorway())?;
    let hear = happens.clone();
    let tray = Tray::new(move |wish, token| {
        let _ = hear.send(Happening::Tray(wish, token));
    })?;
    let hear = happens.clone();
    let noticeboard = Noticeboard::new(move |about, token| {
        let _ = hear.send(Happening::Notice(about, token));
    })?;
    let mut life = Life {
        witness: Witness::new(start::log(&mia)),
        mia,
        windows,
        remote,
        tray,
        noticeboard,
        notices: Notices::new(&Workbench::default(), Instant::now()),
        looked_at: Vec::new(),
        happens,
        engine: None,
        known: Arc::default(),
        desktop: Desktop::here(),
        stays: Instant::now() + OPENING,
        opening: None,
        waiting: Vec::new(),
        unsaid: silent.map(Word::SilentShell),
        followed: None,
        makes_room: false,
    };
    life.start_engine();
    let reason = life.go_on(&happenings);
    life.end(reason, &happenings)
}

/// Becomes the one service for this data, which it stays until the program ends, however it does.
/// `None` if another one works. One that is about to end is waited for.
fn claim(mia: &Mia, build: &Build) -> io::Result<Option<File>> {
    let lock = File::create(mia.run.join("mia.lock"))?;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Some(lock)),
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) => {}
        }
        if !matches!(mia_link::call(&mia.run, build)?, Called::Nobody) {
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Lets other programs of the user see and use the window, but none that this mia has started.
fn debugging(mia: &Mia, happens: &Sender<Happening>) -> io::Result<Debugging> {
    let hear = happens.clone();
    Debugging::open(&mia.run, &mia.data, move |question, answer| {
        let _ = hear.send(Happening::Debug(question, answer));
    })
}

struct Life {
    mia: Mia,
    witness: Witness,
    windows: Windows,
    remote: RemoteDoor,
    /// Stands for the windows while there is none.
    tray: Tray,
    noticeboard: Noticeboard,
    notices: Notices,
    /// The windows that the user looks at.
    looked_at: Vec<WindowId>,
    happens: Sender<Happening>,
    /// `None` while the data cannot be used.
    engine: Option<Arc<Engine>>,
    /// What the engine last knew.
    known: Arc<Workbench>,
    /// Where the user was last.
    desktop: Desktop,
    /// Until then it goes on even with nothing to do, because whoever has started it may want a
    /// window.
    stays: Instant,
    /// Until then it waits for a window that someone is about to open.
    opening: Option<Instant>,
    /// Those who have called in the meantime.
    waiting: Vec<(Call, Reply)>,
    /// What the next window is told.
    unsaid: Option<Word>,
    /// What the notice is about that the user has followed. They see it once mia has started.
    followed: Option<Option<Matter>>,
    /// Another mia waits for this one to end.
    makes_room: bool,
}

impl Life {
    fn go_on(&mut self, happenings: &Receiver<Happening>) -> Reason {
        loop {
            let now = Instant::now();
            self.call_the_user(now);
            if let Some(reason) = self.is_over() {
                return reason;
            }
            if self.opening.is_some_and(|end| end <= now)
                && let Break(reason) = self.nobody_is_opening()
            {
                return reason;
            }
            self.show_tray();
            let stays = Some(self.stays).filter(|end| *end > now);
            let times = [self.opening, stays, self.notices.due()];
            let happening = match times.into_iter().flatten().min() {
                Some(next) => happenings.recv_timeout(next.saturating_duration_since(now)),
                None => happenings.recv().map_err(RecvTimeoutError::from),
            };
            match happening.map(|happening| self.follow(happening)) {
                Ok(Continue(())) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Break(reason)) => return reason,
                Err(RecvTimeoutError::Disconnected) => return Reason::Broken,
            }
        }
    }

    /// Whether there is nothing left to do for this service.
    fn is_over(&self) -> Option<Reason> {
        let under_way = self.known.under_way(Timestamp::now());
        if self.makes_room && under_way.at_work.is_empty() {
            return Some(Reason::MakesRoom);
        }
        let is_wanted = !under_way.is_nothing()
            || Instant::now() < self.stays
            || self.opening.is_some()
            || !self.windows.open().is_empty()
            || self.notices.is_calling()
            || self.remote.status().enabled;
        (!is_wanted).then_some(Reason::Meant)
    }

    fn follow(&mut self, happening: Happening) -> ControlFlow<Reason> {
        match happening {
            Happening::News(workbench) => {
                if self.mia.is_debugged {
                    self.witness.sees(&workbench);
                }
                self.known = workbench;
            }
            Happening::Tray(wish, token) => {
                if let Err(error) = self.start_mia(&wish, token) {
                    eprintln!("mia cannot follow the tray: {error}");
                }
            }
            Happening::Notice(about, token) => {
                if let Err(error) = self.follow_notice(about, token) {
                    eprintln!("mia cannot follow the notice: {error}");
                }
            }
            Happening::Debug(question, answer) => self.debug(question, answer),
            Happening::End => return Break(Reason::Meant),
            Happening::EngineGone => return Break(Reason::Broken),
            Happening::Window(heard) => return self.hear(heard),
        }
        Continue(())
    }

    fn hear(&mut self, heard: Heard) -> ControlFlow<Reason> {
        match heard {
            Heard::Opened(window) => {
                // Others that were open before a crash may still be on their way back.
                if self.opening.is_some() {
                    self.stays = Instant::now();
                }
                if let Some(word) = self.unsaid.take() {
                    self.windows.ask(window, value(&word));
                }
                return self.nobody_is_opening();
            }
            Heard::Closed(window) => self.looked_at.retain(|it| *it != window),
            Heard::Word {
                from: Some(window),
                word,
                reply,
            } => match understood(word) {
                Some(Request::Quit) => {
                    reply.send(value(&()));
                    return Break(Reason::Meant);
                }
                Some(Request::IsSeen(is_seen)) => {
                    self.looked_at.retain(|it| *it != window);
                    self.looked_at.extend(is_seen.then_some(window));
                }
                Some(Request::RemoteStatus) => {
                    reply.send(value(&self.remote.status()));
                }
                Some(Request::ChangeRemote(change)) => {
                    reply.send(value(&self.remote.change(change)));
                }
                Some(Request::TakeCrashReport) => {
                    let report = crash::left_behind(&self.mia.data)
                        .and_then(|path| std::fs::read_to_string(path).ok());
                    reply.send(value(&report));
                }
                None => {}
            },
            Heard::Word {
                from: None,
                word,
                reply,
            } => {
                if let Some(call) = understood(word) {
                    return self.answer(call, reply);
                }
            }
            Heard::Retry => self.start_engine(),
            Heard::End(End::Now) => return Break(Reason::Meant),
            Heard::End(End::WhenIdle) => self.makes_room = true,
        }
        Continue(())
    }

    fn answer(&mut self, mut call: Call, reply: Reply) -> ControlFlow<Reason> {
        if self.opening.is_some() {
            self.waiting.push((call, reply));
            return Continue(());
        }
        self.desktop = call.desktop.clone();
        if call.wish == (Wish::Show { folder: None })
            && let Some(about) = self.followed.take()
        {
            call.wish = Wish::Follow(about);
        }
        let reaction = self.react(call);
        reply.send(value(match &reaction {
            Continue(reaction) => reaction,
            Break(_) => &Reaction::Done,
        }));
        reaction.map_continue(drop)
    }

    /// Does what someone outside of the windows wants, or says that it takes a window.
    fn react(&mut self, call: Call) -> ControlFlow<Reason, Reaction> {
        match &call.wish {
            Wish::RemoteStatus => {
                return Continue(Reaction::Remote(Ok(self.remote.status())));
            }
            Wish::ChangeRemote(change) => {
                let changed = self
                    .remote
                    .change(change.clone())
                    .map_err(|e| Language::of_user(&self.known).refused(&e));
                return Continue(Reaction::Remote(changed));
            }
            _ => {}
        }
        let under_way = self.known.under_way(Timestamp::now());
        if call.wish == Wish::Quit && under_way.at_work.is_empty() {
            return Break(Reason::Meant);
        }
        if let (Wish::Show { folder: Some(it) }, Some(engine)) = (&call.wish, &self.engine) {
            // The window has the list of the projects, and nothing that would be missed.
            drop(engine.send(ProjectCommand::Add(it.clone())));
        }
        // The one that came last is the likeliest to be where the user is.
        let Some(window) = self.windows.open().last().copied() else {
            let can_open = call.desktop.has_display();
            self.opening = can_open.then(|| Instant::now() + OPENING);
            return Continue(Reaction::OpenWindow(call.wish));
        };
        self.windows.ask(window, value(&Word::Called(call)));
        Continue(Reaction::Done)
    }

    /// The window that was about to open is there, or does not come. Those who have called in the
    /// meantime get their answer.
    fn nobody_is_opening(&mut self) -> ControlFlow<Reason> {
        self.opening = None;
        for (call, reply) in mem::take(&mut self.waiting) {
            self.answer(call, reply)?;
        }
        Continue(())
    }

    /// Shows what a notice is about in a window, wherever that is.
    fn follow_notice(&mut self, about: Option<Matter>, token: Option<String>) -> io::Result<()> {
        let Some(window) = self.windows.open().last().copied() else {
            self.followed = Some(about);
            return self.start_mia(&Wish::Show { folder: None }, token);
        };
        let call = Call {
            wish: Wish::Follow(about),
            desktop: self.desktop.clone().with_token(token),
        };
        self.windows.ask(window, value(&Word::Called(call)));
        Ok(())
    }

    /// Starts mia where the user is, as a launcher does it.
    fn start_mia(&self, wish: &Wish, token: Option<String>) -> io::Result<()> {
        let mut mia = self.mia.command();
        self.desktop.clone().with_token(token).place(&mut mia);
        if *wish == Wish::Quit {
            mia.arg("quit");
        }
        let mut mia = mia.stdin(Stdio::null()).spawn()?;
        // It goes on by itself, but somebody has to take note of its end.
        thread::spawn(move || mia.wait());
        Ok(())
    }

    /// Does what whoever debugs mia wants, or has a window do it.
    fn debug(&self, question: DebugQuestion, answer: Responder<ToolResult>) {
        let call = match question.clone().read() {
            Ok(DebugCall::Mia(call)) => call,
            Ok(DebugCall::Page(_) | DebugCall::Window(_)) => return self.pass_on(question, answer),
            Err(advice) => return tell(answer, ToolResult::error(advice)),
        };
        let Some(engine) = self.engine.clone() else {
            let words = "mia knows nothing, because it cannot use its data. Its window says why";
            return tell(answer, ToolResult::error(words));
        };
        let witness = self.witness.clone();
        thread::spawn(move || tell(answer, witness.answer(call, &engine)));
    }

    /// Has a window do what whoever debugs mia wants.
    fn pass_on(&self, question: DebugQuestion, answer: Responder<ToolResult>) {
        let Some(window) = self.windows.open().last().copied() else {
            let words = "mia runs without a window. To open one, start mia again with the same \
                 `--data`";
            return tell(answer, ToolResult::error(words));
        };
        let reply = self.windows.ask(window, value(&Word::Debug(question)));
        // Some things take a while, and the service goes on meanwhile.
        thread::spawn(move || {
            let result = reply.wait().ok().and_then(understood);
            let closed = || ToolResult::error("the window has closed meanwhile");
            tell(answer, result.unwrap_or_else(closed));
        });
    }

    /// Tells the user what has begun to need them while they were elsewhere.
    fn call_the_user(&mut self, now: Instant) {
        let (is_seen, language) = (!self.looked_at.is_empty(), Language::of_user(&self.known));
        let notice = self.notices.look(&self.known, is_seen, language, now);
        if let Some(notice) = notice {
            for window in self.windows.open_remote() {
                let word = Word::Notice {
                    title: notice.title.clone(),
                    body: notice.body.clone(),
                    about: notice.about,
                };
                self.windows.ask(window, value(&word));
            }
            self.noticeboard.show(notice);
        }
    }

    fn show_tray(&mut self) {
        let expects_one = self.opening.is_some() || Instant::now() < self.stays;
        let is_alone = !expects_one && self.windows.open().is_empty();
        let language = Language::of_user(&self.known);
        self.tray.show(is_alone.then_some((&*self.known, language)));
    }

    /// Lets the windows see what the engine knows, or why there is none.
    fn start_engine(&mut self) {
        if self.engine.is_some() {
            return;
        }
        let state = Engine::start(self.world()).map(Arc::new);
        if let Ok(engine) = &state {
            let mut news = engine.workbench();
            self.known = news.next_blocking().unwrap_or_default();
            self.notices = Notices::new(&self.known, Instant::now());
            self.engine = Some(engine.clone());
            let happens = self.happens.clone();
            thread::spawn(move || {
                while let Some(workbench) = news.next_blocking() {
                    let _ = happens.send(Happening::News(workbench));
                }
                let _ = happens.send(Happening::EngineGone);
            });
        }
        self.windows.show(state.map_err(|error| Trouble {
            cause: cause(error),
            folder: self.mia.data.clone(),
        }));
    }

    /// Has the windows close, and gives them time for what they still have to say.
    fn close_windows(&self, happenings: &Receiver<Happening>) {
        for window in self.windows.open() {
            self.windows.ask(window, value(&Word::Close));
        }
        let end = Instant::now() + CLOSING;
        while !self.windows.open().is_empty() {
            let left = end.saturating_duration_since(Instant::now());
            // Each one that closes is something that happens.
            if happenings.recv_timeout(left).is_err() {
                break;
            }
        }
    }

    fn world(&self) -> World {
        World {
            data: self.mia.data.clone(),
            run: self.mia.run.clone(),
            program: self.mia.program.clone(),
            agents: mia_agents::agents(),
            browser: Arc::new(Browser::new(self.mia.data.join("browser"))),
            environment: env::vars_os().collect(),
            keyring: Arc::new(mia_engine::SystemKeyring),
            listens_in: self.mia.is_debugged,
            clock: Box::new(Timestamp::now),
        }
    }

    fn end(self, reason: Reason, happenings: &Receiver<Happening>) -> io::Result<()> {
        match reason {
            Reason::Meant => {
                self.close_windows(happenings);
                self.windows.goodbye();
            }
            Reason::MakesRoom | Reason::Broken => drop(self.windows),
        }
        if let Some(engine) = self.engine {
            engine.quit(LIMIT);
        }
        match reason {
            Reason::Broken => Err(io::Error::other("mia's service has stopped working")),
            Reason::Meant | Reason::MakesRoom => Ok(()),
        }
    }
}

fn tell(whoever_asked: Responder<ToolResult>, answer: ToolResult) {
    // They may have lost patience.
    let _ = whoever_asked.send(answer);
}

fn cause(error: StartError) -> DataError {
    match error {
        StartError::AlreadyRunning => DataError::InUse,
        StartError::Store(mia_store::Error::Newer { .. }) => DataError::Newer,
        StartError::Store(mia_store::Error::Damaged(reason)) => DataError::Damaged(reason),
        error => DataError::Unreachable(error.to_string()),
    }
}

fn value(word: &impl Serialize) -> Value {
    serde_json::to_value(word).expect("a word is plain data")
}

/// `None` if it is no word that this mia knows.
fn understood<T: for<'a> Deserialize<'a>>(word: Value) -> Option<T> {
    serde_json::from_value(word).ok()
}
