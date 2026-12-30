//! An engine in a world of its own.

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use jiff::{SignedDuration, Timestamp};
use mia_browser::Browser;
use mia_domain::*;
use mia_engine::{Engine, Follower, MemoryKeyring, News, World};
use mia_terminal::Terminal;
use tempfile::TempDir;
use uuid::Uuid;

use crate::agent::{Actor, PATIENCE, SCRIPTED, Stage, agents};

/// The file in the folder of a test in which git finds who the user is.
const AUTHOR: &str = "gitconfig";

pub struct Bench {
    // It goes first, because the engine waits until every agent has left.
    pub stage: Stage,
    pub engine: Arc<Engine>,
    workbench: Mutex<Watched>,
    pub folder: Arc<TempDir>,
    pub keyring: Arc<MemoryKeyring>,
    /// mia's own folder, in memory: so many small tests would keep a disk busy.
    pub data: Arc<TempDir>,
    /// What time it is for the engine. `None` follows the real clock.
    time: Arc<Mutex<Option<Timestamp>>>,
}

/// What the window knows of the workbench.
struct Watched {
    news: Receiver<Arc<Workbench>>,
    latest: Arc<Workbench>,
}

/// An example of this crate that does what mia itself is started for. It is built with the tests.
fn program() -> PathBuf {
    let test = env::current_exe().unwrap();
    test.ancestors()
        .map(|folder| folder.join("examples/scripts"))
        .find(|it| it.is_file())
        .expect("the example is built with the tests")
}

/// Follows on a thread of its own, so that a test does not wait forever for news.
pub fn follow<T: Send + 'static>(mut follower: Follower<T>) -> Receiver<T> {
    let (sender, news) = mpsc::channel();
    thread::spawn(move || {
        while let Some(news) = follower.next_blocking() {
            if sender.send(news).is_err() {
                break;
            }
        }
    });
    news
}

impl Bench {
    pub fn new() -> Self {
        let folder = Arc::new(tempfile::tempdir().unwrap());
        let keyring = Arc::new(MemoryKeyring::new());
        let bench = Self::open(folder, in_memory(), keyring, Arc::default());
        bench.has_author(true);
        bench
    }

    /// Whether git knows in whose name mia commits.
    pub fn has_author(&self, is_known: bool) {
        let config = if is_known {
            "[user]\nname = Lin\nemail = lin@example.com\n"
        } else {
            "[user]\nuseConfigOnly = true\n"
        };
        fs::write(self.folder.path().join(AUTHOR), config).unwrap();
    }

    fn open(
        folder: Arc<TempDir>,
        data: Arc<TempDir>,
        keyring: Arc<MemoryKeyring>,
        time: Arc<Mutex<Option<Timestamp>>>,
    ) -> Self {
        let clock = time.clone();
        let (agents, stage) = agents();
        let engine = Engine::start(World {
            data: data.path().into(),
            run: data.path().join("run"),
            program: program(),
            agents,
            browser: Arc::new(Browser::new(data.path().join("browser"))),
            environment: environment(folder.path()),
            keyring: keyring.clone(),
            listens_in: false,
            clock: Box::new(move || clock.lock().unwrap().unwrap_or_else(Timestamp::now)),
        });
        let engine = Arc::new(engine.expect("the engine starts"));
        let news = follow(engine.workbench());
        let latest = news.recv().unwrap();
        Self {
            stage,
            engine,
            workbench: Mutex::new(Watched { news, latest }),
            folder,
            keyring,
            data,
            time,
        }
    }

    /// Sets the engine's clock, which stands still from then on, and has it look there.
    pub fn at(&self, time: &str) {
        *self.time.lock().unwrap() = Some(time.parse().unwrap());
        self.does(Command::Retry);
    }

    /// Starts mia again after it was quit. The agents that were on the stage have to leave it.
    pub fn restart(self) -> Self {
        let Self {
            engine,
            folder,
            keyring,
            data,
            time,
            ..
        } = self;
        drop(engine);
        Self::open(folder, data, keyring, time)
    }

    /// Quits mia, and starts it again at this time.
    pub fn closed_until(self, time: &str) -> Self {
        assert!(self.engine.quit(PATIENCE));
        *self.time.lock().unwrap() = Some(time.parse().unwrap());
        self.restart()
    }

    /// Starts another mia with what a power cut at this moment would have left on the disk.
    pub fn after_power_cut(&self) -> Self {
        let time = *self.time.lock().unwrap();
        self.after_power_cut_until(time)
    }

    pub fn after_power_cut_until(&self, time: Option<Timestamp>) -> Self {
        let data = in_memory();
        copy(self.data.path(), data.path());
        Self::open(
            self.folder.clone(),
            data,
            self.keyring.clone(),
            Arc::new(Mutex::new(time)),
        )
    }

    /// Whether this text is in any of mia's own files.
    pub fn has_written(&self, text: &str) -> bool {
        let mut folders = vec![self.data.path().to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let entry = entry.unwrap();
                let kind = entry.file_type().unwrap();
                if kind.is_dir() {
                    folders.push(entry.path());
                } else if kind.is_file() {
                    let bytes = fs::read(entry.path()).unwrap();
                    if String::from_utf8_lossy(&bytes).contains(text) {
                        return true;
                    }
                }
            }
        }
        false
    }

    #[track_caller]
    pub fn does(&self, command: impl Into<Command>) {
        self.tries(command).expect("mia does it");
    }

    pub fn tries(&self, command: impl Into<Command>) -> Result<(), Refused> {
        self.engine.send(command).wait()
    }

    /// The workbench after everything that has been asked for so far.
    pub fn now(&self) -> Arc<Workbench> {
        let workbench = self.engine.workbench().next_blocking();
        workbench.expect("the engine runs")
    }

    /// The workbench as soon as it is as described.
    #[track_caller]
    pub fn sees(&self, description: impl Fn(&Workbench) -> bool) -> Arc<Workbench> {
        let mut watched = self.workbench.lock().unwrap();
        let end = Instant::now() + PATIENCE;
        while !description(&watched.latest) {
            match watched.news.recv_timeout(end - Instant::now()) {
                Ok(news) => watched.latest = news,
                Err(error) => panic!("{error}, and it is {:#?}", watched.latest),
            }
        }
        watched.latest.clone()
    }

    #[track_caller]
    pub fn sees_state(&self, session: SessionId, state: &SessionState) -> Session {
        let is_there = |workbench: &Workbench| {
            workbench
                .session(session)
                .is_some_and(|session| session.state == *state)
        };
        self.sees(is_there).session(session).unwrap().clone()
    }

    /// A folder that the user has added, trusted or not.
    pub fn project(&self, name: &str, trusted: bool) -> ProjectId {
        let path = self.folder.path().join(name);
        fs::create_dir_all(&path).unwrap();
        self.does(ProjectCommand::Add(path));
        let workbench = self.sees(|it| it.projects.iter().any(|project| project.name == name));
        let known = |project: &&Project| project.name == name;
        let project = workbench.projects.iter().find(known).unwrap().id;
        if trusted {
            self.does(ProjectCommand::Trust { project, trusted });
        }
        project
    }

    /// A project that the user trusts, with one commit, in which there is a `README.md`.
    pub fn repository(&self, name: &str) -> ProjectId {
        let path = self.folder.path().join(name);
        fs::create_dir(&path).unwrap();
        let begin = "echo '# Decoder' > README.md && git init -q -b main && git add . && \
            git -c user.name=Lin -c user.email=lin@example.com commit -q -m Begin";
        let mut shell = std::process::Command::new("sh");
        let begun = shell.current_dir(&path).args(["-c", begin]).status();
        assert!(begun.unwrap().success());
        self.project(name, true)
    }

    /// A session of the user's own, which is not started yet.
    pub fn new_session(&self, project: ProjectId) -> NewSession {
        NewSession {
            id: new_id(),
            project,
            agent: agent_of(SCRIPTED),
            mode: None,
            permission: PermissionMode::Ask,
        }
    }

    /// A session of the user's own in a trusted project, with its agent ready.
    pub fn session(&self) -> (SessionId, Actor) {
        let new = self.new_session(self.project("work", true));
        let session = new.id;
        self.does(SessionCommand::Start(new));
        let actor = self.stage.enter();
        self.sees_state(session, &SessionState::Idle(None));
        (session, actor)
    }

    pub fn bot(&self, name: &str) -> BotId {
        let bot = new_bot(name);
        let id = bot.id;
        let identity = "Never push to main.".into();
        self.does(BotCommand::Create { bot, identity });
        id
    }

    pub fn tell(&self, bot: BotId, text: &str) {
        self.tell_in(space(bot), text);
    }

    pub fn tell_in(&self, space: Space, text: &str) {
        let words = text.into();
        self.does(BotCommand::Tell { space, words });
    }

    /// The space of a bot in a project that it comes to now.
    pub fn joins(&self, bot: BotId, project: ProjectId) -> Space {
        self.does(BotCommand::Join { bot, project });
        Space::in_project(bot, project)
    }

    #[track_caller]
    pub fn home(&self, bot: BotId) -> SessionId {
        let space = space(bot);
        let workbench = self.sees(|workbench| workbench.home(space).is_some());
        workbench.home(space).unwrap().id
    }

    /// The terminal of a session as soon as it is there.
    pub fn terminal(&self, session: SessionId) -> Arc<Terminal> {
        let shown = follow(self.engine.session(session));
        loop {
            if let Some(terminal) = shown.recv_timeout(PATIENCE).unwrap().terminal {
                return terminal;
            }
        }
    }

    /// A bot that has begun a turn in its Home.
    pub fn busy_bot(&self, name: &str) -> (BotId, Actor) {
        let bot = self.bot(name);
        (bot, self.busy_in(space(bot)))
    }

    /// A turn that a bot has begun in its Home of this space.
    pub fn busy_in(&self, space: Space) -> Actor {
        self.tell_in(space, "Begin");
        let home = self.stage.enter();
        home.begins();
        home
    }

    /// The worker with this name.
    #[track_caller]
    pub fn worker(&self, name: &str) -> SessionId {
        let named = |session: &&Session| {
            session.title == name && matches!(session.role, Role::Worker { .. })
        };
        let workbench = self.sees(|it| it.sessions.iter().any(|session| named(&session)));
        workbench.sessions.iter().find(named).unwrap().id
    }

    /// The verdict on a worker, as soon as there is one.
    #[track_caller]
    pub fn sees_verdict(&self, worker: SessionId) -> Verdict {
        let verdict = |it: &Workbench| it.session(worker).and_then(|session| session.verdict);
        verdict(&self.sees(|workbench| verdict(workbench).is_some())).unwrap()
    }

    pub fn say(&self, session: SessionId, text: &str) {
        self.does(SessionCommand::Say {
            session,
            words: text.into(),
            steer: false,
        });
    }

    /// Everything in the transcript so far.
    pub fn transcript(&self, session: SessionId) -> Vec<Entry> {
        let news = self.engine.session(session).next_blocking();
        entries(&news.expect("the session exists"))
    }

    /// Waits until the transcript is as described.
    #[track_caller]
    pub fn reads(&self, session: SessionId, description: impl Fn(&[Entry]) -> bool) -> Vec<Entry> {
        let follower = follow(self.engine.session(session));
        let mut entries = Vec::new();
        let end = Instant::now() + PATIENCE;
        loop {
            match follower.recv_timeout(end - Instant::now()) {
                Ok(news) => entries.extend(news.events.into_iter().map(|event| event.entry)),
                Err(error) => panic!("{error}, and it is {entries:#?}"),
            }
            if description(&entries) {
                return entries;
            }
        }
    }
}

pub fn entries(news: &News) -> Vec<Entry> {
    news.events
        .iter()
        .map(|event| event.entry.clone())
        .collect()
}

pub fn new_id<T: From<Uuid>>() -> T {
    Uuid::new_v4().into()
}

pub fn agent_of(id: &str) -> AgentChoice {
    AgentChoice {
        agent: AgentId(id.into()),
        selection: Selection::default(),
    }
}

/// Where a bot sits as long as nobody has given it a project.
pub fn space(bot: BotId) -> Space {
    Space::without_project(bot)
}

pub fn new_bot(name: &str) -> Bot {
    Bot {
        id: new_id(),
        name: name.into(),
        position: "engineer".into(),
        job: "Keeps the decoder fast.".into(),
        portrait: Portrait::for_new_bot(None, &[]),
        agent: agent_of(SCRIPTED),
        mode: None,
        permission: PermissionMode::Ask,
        paused: false,
        paused_in: Default::default(),
        browser: true,
        template: None,
    }
}

pub fn text(text: &str) -> Entry {
    Entry::Passage(Passage::Text(text.into()))
}

pub fn ended(outcome: Outcome) -> Entry {
    Entry::Ended {
        outcome,
        usage: None,
    }
}

pub fn failed() -> Outcome {
    Outcome::Failed {
        reason: "500".into(),
        retry_at: None,
    }
}

/// The agent has reached a limit that ends after this time.
pub fn limited(milliseconds: i64) -> Outcome {
    Outcome::Failed {
        reason: "429".into(),
        retry_at: Some(Timestamp::now() + SignedDuration::from_millis(milliseconds)),
    }
}

/// The states of what is in the queue of a session, with the texts.
pub fn queue(session: &Session) -> Vec<(&str, PromptState)> {
    let prompts = session.queue.prompts().iter();
    prompts.map(|it| (&*it.words.text, it.state)).collect()
}

/// The world of the tests, with a stand-in for `gh` that finds its part in `stage`.
fn environment(stage: &Path) -> Vec<(OsString, OsString)> {
    let stand_ins = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stand-in").into();
    let path = env::var_os("PATH").unwrap();
    let path = env::join_paths([stand_ins].into_iter().chain(env::split_paths(&path)));
    let mut environment: Vec<_> = env::vars_os().collect();
    environment.push(("PATH".into(), path.unwrap()));
    environment.push(("STAGE".into(), stage.into()));
    environment.push(("GIT_CONFIG_GLOBAL".into(), stage.join(AUTHOR).into()));
    environment
}

fn in_memory() -> Arc<TempDir> {
    Arc::new(tempfile::tempdir_in("/dev/shm").unwrap())
}

fn copy(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let to = to.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir(&to).unwrap();
            copy(&entry.path(), &to);
        } else if kind.is_file() {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// Waits for something on the disk, about which nobody is told.
#[track_caller]
pub fn wait_until(is_so: impl Fn() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !is_so() {
        assert!(Instant::now() < end, "it did not happen");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Gives the engine time to do something that it must not do.
pub fn a_while() {
    thread::sleep(Duration::from_millis(200));
}

/// Waits for something that nobody announces.
#[track_caller]
pub fn eventually(happens: impl Fn() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !happens() {
        assert!(Instant::now() < end, "it does not happen");
        thread::sleep(Duration::from_millis(10));
    }
}
