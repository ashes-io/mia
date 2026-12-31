use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsString,
    io,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

use mia_agents::{Agent, Overheard};
use mia_bridge::Bridge;
use mia_browser::Browser;
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, ChangedFile, Command, Event, FolderListing,
    Installation, KeptWorkflow, Live, Loss, MemoryFilter, MemoryHit, MemoryQuery, MemoryRecord,
    ModelSpec, Obstacle, Picture, PictureId, Profile, ProjectId, Refused, Review, Run, Secret,
    SessionId, SessionInstructions, Space, Workbench, Written,
};
use mia_keyring::Keyring;
use mia_memory::{MemoryStore, MemoryStoreError};
use mia_models::{Draft, Helper};
use mia_store::{Error, Position, SpaceFolder, Store};
use mia_terminal::Terminal;
use serde::{Deserialize, Serialize};

use crate::{
    core::{Clock, Core, Inbox, LookersOn, all_agents},
    drafts::Drafts,
    follower::{Feed, Follower},
    launch::Sender,
    ledger::Ledger,
    pages,
    worktrees::Worktrees,
};

/// What the engine needs of the world around it.
pub struct World {
    /// mia's own folder below the user's data directory.
    pub data: PathBuf,
    /// Where the socket for the agents goes: a folder of mia's own that is gone after a restart
    /// of the system.
    pub run: PathBuf,
    /// The program that has the commands `mcp` and `hook`: mia itself.
    pub program: PathBuf,
    /// The agents that mia knows, usually [`mia_agents::agents`].
    pub agents: Vec<Box<dyn Agent>>,
    /// The browser for the pages of the sessions. Nothing of it runs until a page is opened.
    pub browser: Arc<Browser>,
    /// What the user's own programs get to see, usually all that mia itself does.
    pub environment: Vec<(OsString, OsString)>,
    /// Where secret environment variables of agents are kept.
    pub keyring: Arc<dyn Keyring>,
    /// Whether to keep what mia and the programs of the sessions say to each other, for
    /// [`Engine::overheard`].
    pub listens_in: bool,
    pub clock: Clock,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("Mia is already running")]
    AlreadyRunning,
    #[error(transparent)]
    Store(Error),
    #[error(transparent)]
    Memory(MemoryStoreError),
    #[error("agents cannot reach Mia: {0}")]
    Bridge(io::Error),
    #[error("the system refuses a thread: {0}")]
    Thread(io::Error),
}

/// The heart of mia: runs sessions, bots and workers, whether a window is open or not.
///
/// All methods return at once. Dropping the engine quits it.
pub struct Engine {
    inbox: Inbox,
    agents: Vec<Arc<dyn Agent>>,
    browser: Arc<Browser>,
    /// Says nothing, but hangs up when the engine's thread has ended.
    ended: Mutex<mpsc::Receiver<()>>,
}

/// What comes of something the engine was asked for. Nobody has to wait for it.
pub struct Answer<T>(async_channel::Receiver<Result<T, Refused>>);

impl<T> Answer<T> {
    /// One that comes through the sender. If that is dropped, mia is about to end.
    pub fn later() -> (Sender<T>, Self) {
        let (sender, receiver) = async_channel::bounded(1);
        (sender, Self(receiver))
    }

    pub async fn get(self) -> Result<T, Refused> {
        self.0.recv().await.unwrap_or(Err(Refused::Quitting))
    }

    /// Like `get`, for a thread that has nothing else to do.
    pub fn wait(self) -> Result<T, Refused> {
        self.0.recv_blocking().unwrap_or(Err(Refused::Quitting))
    }
}

impl<T> From<Result<T, Refused>> for Answer<T> {
    /// An answer that is known already.
    fn from(result: Result<T, Refused>) -> Self {
        let (sender, answer) = Self::later();
        let _ = sender.try_send(result);
        answer
    }
}

/// What is new in a session. The first news say how things are.
#[derive(Default)]
pub struct News {
    /// New entries of the transcript, or the last ones there are, oldest first.
    pub events: Vec<Event>,
    /// Where the entries before the first ones end, for [`Engine::earlier`].
    pub earlier: Option<Position>,
    pub live: Live,
    /// The agent's own interface, while it runs in Terminal mode.
    pub terminal: Option<Arc<Terminal>>,
}

/// Part of a transcript, oldest entry first.
#[derive(Debug, Serialize, Deserialize)]
pub struct Page {
    pub events: Vec<Event>,
    /// Where the page before this one ends, if there is one.
    pub earlier: Option<Position>,
}

/// How long dropping the engine waits at most. An agent that does not end when it is asked to is
/// killed after five seconds.
const PATIENCE: Duration = Duration::from_secs(10);

impl Engine {
    /// Opens everything mia knows and begins to work. Whatever was cut off when mia last ended
    /// is marked as such, and only what was never begun starts by itself.
    pub fn start(world: World) -> Result<Self, StartError> {
        let (store, workbench) = Store::open(&world.data).map_err(|error| match error {
            Error::InUse => StartError::AlreadyRunning,
            error => StartError::Store(error),
        })?;
        let memory = Arc::new(MemoryStore::open(&world.data).map_err(StartError::Memory)?);
        let startup_now = (world.clock)();
        let _ = memory.import_legacy_markdown(&world.data, startup_now);
        {
            let memory_bg = memory.clone();
            thread::spawn(move || {
                let _ = memory_bg.maintain(startup_now);
            });
        }
        let (inbox, tasks) = Inbox::new();
        let bridge = Bridge::open(&world.run, {
            let inbox = inbox.clone();
            move |request| inbox.put(move |core| core.asked(request))
        })
        .map_err(|error| match error.kind() {
            io::ErrorKind::AddrInUse => StartError::AlreadyRunning,
            _ => StartError::Bridge(error),
        })?;
        let mut core = Core {
            ledger: Ledger::new(store, workbench),
            agents: world.agents.into_iter().map(Arc::from).collect(),
            bridge: Arc::new(bridge),
            browser: world.browser.clone(),
            program: world.program,
            private: world.data.join("sessions"),
            environment: world.environment,
            keyring: world.keyring,
            worktrees: Worktrees::new(world.data.join("worktrees")),
            workflows: world.data.join("workflows"),
            programs: Default::default(),
            lives: Default::default(),
            taps: world.listens_in.then(Default::default),
            leaving: Vec::new(),
            errands: Default::default(),
            drafts: Drafts::default(),
            staffing: Default::default(),
            scripts: Default::default(),
            escalated_landings: Default::default(),
            memory_versions: Default::default(),
            memory,
            inbox: inbox.clone(),
            clock: world.clock,
            lookers_on: LookersOn::default(),
            after_saving: Vec::new(),
            receipts: Vec::new(),
            stirred: false,
            turns: Vec::new(),
            due: None,
            joins_due: HashMap::new(),
            answers_due: None,
            quitting: false,
        };
        core.recover().map_err(StartError::Store)?;
        pages::follow(&core.browser, inbox.clone()).map_err(StartError::Thread)?;
        let agents = core.agents.clone();
        let (alive, ended) = mpsc::channel();
        thread::Builder::new()
            .name("engine".into())
            .spawn(move || {
                core.run(&tasks);
                drop(alive);
            })
            .map_err(StartError::Thread)?;
        Ok(Self {
            inbox,
            agents,
            browser: world.browser,
            ended: Mutex::new(ended),
        })
    }

    /// Has the engine do something. The answer comes once that is saved, under way and known to
    /// everyone who follows.
    pub fn send(&self, command: impl Into<Command>) -> Answer<()> {
        let command = command.into();
        let (sender, answer) = Answer::later();
        self.inbox.put(move |core| core.command(command, sender));
        answer
    }

    /// Follows everything mia knows.
    pub fn workbench(&self) -> Follower<Arc<Workbench>> {
        let (feed, follower) = Feed::new();
        self.inbox.put(move |core| core.follow_workbench(feed));
        follower
    }

    /// Follows one session closely: what is said in it, and what goes on at this moment.
    pub fn session(&self, session: SessionId) -> Follower<News> {
        let (feed, follower) = Feed::new();
        self.inbox
            .put(move |core| core.follow_session(session, feed));
        follower
    }

    /// Follows what a worker has changed. mia looks again whenever the worker has done something,
    /// and now and then because others may have.
    pub fn review(&self, worker: SessionId) -> Follower<Result<Review, Refused>> {
        let (feed, follower) = Feed::new();
        self.inbox.put(move |core| core.follow_review(worker, feed));
        follower
    }

    /// All lines of a changed file as one hunk of a unified diff, for whoever follows the review it
    /// is from. If the file has changed once more since, a new review is about to come.
    pub fn compare(&self, worker: SessionId, file: ChangedFile) -> Answer<String> {
        self.ask_for(move |core, answer| core.compare(worker, file, answer))
    }

    /// What would be lost if the changes of a worker were discarded.
    pub fn loss(&self, worker: SessionId) -> Answer<Loss> {
        self.ask_for(move |core, answer| core.loss(worker, answer))
    }

    /// Keeps a picture that the user is about to show to the agent of a session, for as long as
    /// there is the session. `id` is a new one. Returns the file, which the agent can read.
    pub fn keep_picture(
        &self,
        session: SessionId,
        id: PictureId,
        picture: Picture,
    ) -> Answer<PathBuf> {
        self.ask_for(move |core, answer| core.keep_picture(session, id, picture, answer))
    }

    /// A picture that was kept with a session or, without one, one of the user's own.
    pub fn picture(&self, session: Option<SessionId>, id: PictureId) -> Answer<Picture> {
        self.ask_for(move |core, answer| core.show_picture(session, id, answer))
    }

    /// Keeps a file that the user has dropped or chosen on another computer with `session`, and
    /// returns its path on the service's machine so the agent can read it.
    pub fn keep_file(
        &self,
        session: Option<SessionId>,
        name: String,
        content: Vec<u8>,
    ) -> Answer<PathBuf> {
        self.ask_for(move |core, answer| core.keep_file(session, name, content, answer))
    }

    /// What lies inside a folder on the service's machine, expanding `~` to the service's home.
    pub fn list_folder(&self, path: Option<PathBuf>) -> Answer<FolderListing> {
        self.ask_for(move |core, answer| core.list_folder(path, answer))
    }

    /// The files of a project by their paths from its folder, without those that git ignores. A
    /// worker has files of its own.
    pub fn list_files(
        &self,
        project: ProjectId,
        session: Option<SessionId>,
    ) -> Answer<Vec<String>> {
        self.ask_for(move |core, answer| core.list_files(project, session, answer))
    }

    /// Reads the bytes of a completed browser download belonging to `session`.
    pub fn read_download(&self, session: SessionId, path: PathBuf) -> Answer<Vec<u8>> {
        let browser = self.browser.clone();
        let (sender, answer) = Answer::later();
        thread::spawn(move || {
            let read = browser
                .read_download(session, &path)
                .map_err(|e| Refused::Unreadable(e.to_string()));
            let _ = sender.try_send(read);
        });
        answer
    }

    /// Up to `limit` entries of a transcript that come before others.
    pub fn earlier(&self, session: SessionId, before: Position, limit: u32) -> Answer<Page> {
        self.ask(move |core| core.page(session, Some(before), limit))
    }

    /// What mia and the programs of a session have said to each other lately, after the message with
    /// this number. It is as it went over the wire, except for what lets an agent use mia. Nothing
    /// if the engine does not [listen in](World::listens_in).
    pub fn overheard(&self, session: SessionId, after: u64) -> Answer<Vec<Overheard>> {
        self.ask(move |core| {
            let known = core.ledger.workbench().session(session);
            known.ok_or(Refused::Gone)?;
            let taps = core.taps.as_ref();
            let tap = taps.and_then(|taps| taps.get(&session));
            Ok(tap.map(|tap| tap.since(after)).unwrap_or_default())
        })
    }

    /// What came of an automation up to now: its last runs, up to `limit`, the newest first.
    pub fn runs(&self, automation: AutomationId, limit: u32) -> Answer<Vec<Run>> {
        self.ask(move |core| {
            let known = core.ledger.workbench().automation(automation);
            known.ok_or(Refused::Gone)?;
            let runs = core.ledger.runs(automation, limit);
            runs.map_err(|error| Refused::Unreadable(error.to_string()))
        })
    }

    /// Where a bot has its identity, and what it remembers in this space.
    pub fn space_folder(&self, space: Space) -> Answer<SpaceFolder> {
        self.ask(move |core| {
            if !core.ledger.workbench().has_space(space) {
                return Err(Refused::Gone);
            }
            let folder = core.ledger.space_folder(space);
            folder.map_err(|error| Refused::Unreadable(error.to_string()))
        })
    }

    /// The bot's identity file alongside Markdown projections of its space and project memory.
    pub fn files(&self, space: Space) -> Answer<BTreeMap<BotFile, Written>> {
        self.ask_for(move |core, answer| core.files_for_space(space, answer))
    }

    /// What is in a project's shared memory files right now.
    pub fn project_files(&self, project: ProjectId) -> Answer<BTreeMap<BotFile, Written>> {
        self.ask_for(move |core, answer| core.files_for_project(project, answer))
    }

    /// Runs offline bilingual hybrid lexical and vector retrieval against the memory store.
    pub fn search_memory(&self, query: MemoryQuery) -> Answer<Vec<MemoryHit>> {
        self.ask_for(move |core, answer| core.search_memory(query, answer))
    }

    /// Lists structured memory records matching `filter` from the dedicated memory store.
    pub fn list_memory(&self, filter: MemoryFilter) -> Answer<Vec<MemoryRecord>> {
        self.ask_for(move |core, answer| core.list_memory(filter, answer))
    }

    /// The exact startup instructions and Mia tools of a session, as launched if its program runs
    /// now, or as it would start next.
    pub fn instructions(&self, session: SessionId) -> Answer<SessionInstructions> {
        self.ask(move |core| core.instructions(session))
    }

    /// The workflow scripts kept for a bot in this space, in its trusted project and for all
    /// projects.
    pub fn workflows(&self, space: Space) -> Answer<Vec<KeptWorkflow>> {
        self.ask_for(move |core, answer| {
            if core.ledger.workbench().bot(space.bot).is_none() {
                let _ = answer.try_send(Err(Refused::Gone));
                return;
            }
            let has_project = space
                .project
                .and_then(|id| core.ledger.workbench().project(id))
                .is_some_and(|project| project.trusted);
            let shelf = core.shelf(Some(space));
            core.in_background(
                move || shelf.kept(has_project),
                move |_, kept| {
                    let _ = answer.try_send(Ok(kept));
                },
            );
        })
    }

    /// Saves a workflow script in `.mia/workflows` of the space's project, or for all projects
    /// when the space belongs to none.
    pub fn keep_workflow(&self, space: Space, name: String, script: String) -> Answer<()> {
        self.ask_for(move |core, answer| {
            if core.ledger.workbench().bot(space.bot).is_none() {
                let _ = answer.try_send(Err(Refused::Gone));
                return;
            }
            if let Some(project_id) = space.project {
                let Some(project) = core.ledger.workbench().project(project_id) else {
                    let _ = answer.try_send(Err(Refused::Gone));
                    return;
                };
                if !project.trusted {
                    let _ = answer.try_send(Err(Obstacle::NotTrusted.into()));
                    return;
                }
            }
            let shelf = core.shelf(Some(space));
            core.in_background(
                move || {
                    shelf
                        .keep(&name, &script)
                        .map(|_| ())
                        .map_err(Refused::NotWritten)
                },
                move |_, outcome| {
                    let _ = answer.try_send(outcome);
                },
            );
        })
    }

    /// Every agent there is with these settings, whether it is installed or not.
    pub fn agents(&self, settings: &AgentSettings) -> Vec<Profile> {
        let agents = all_agents(&self.agents, settings);
        agents.iter().map(|agent| agent.profile()).collect()
    }

    /// The browser with the pages of the sessions.
    pub fn browser(&self) -> &Arc<Browser> {
        &self.browser
    }

    /// Asks an agent for its models. It is started for that, which can take seconds.
    pub fn models(&self, agent: AgentId) -> Answer<Vec<ModelSpec>> {
        self.ask_for(move |core, answer| core.ask_for_models(&agent, answer))
    }

    /// Looks where the user has an agent. Its program is run for that, to ask for its version.
    pub fn find(&self, agent: AgentId) -> Answer<Installation> {
        self.ask_for(move |core, answer| core.find_agent(&agent, answer))
    }

    /// Puts the value of a secret environment variable for an agent into the keyring.
    pub fn store_variable(&self, agent: AgentId, name: String, secret: Secret) -> Answer<()> {
        self.ask_for(move |core, answer| core.store_variable(agent, name, secret, answer))
    }

    /// Removes the value of a secret environment variable for an agent from the keyring.
    pub fn delete_variable(&self, agent: AgentId, name: String) -> Answer<()> {
        self.ask_for(move |core, answer| core.delete_variable(agent, name, answer))
    }

    /// Has a helper write a short text for the user, such as a commit message for a diff, in the
    /// language of mia. There is always a draft; if whoever should have written it could not, that
    /// is said in it.
    pub fn draft(&self, helper: Helper, material: String) -> Answer<Draft> {
        self.ask_for(move |core, answer| core.draft(helper, material, answer))
    }

    /// Like `draft`, about the changes of a worker: a commit message for what is not committed
    /// yet, or the text of a pull request with all of them.
    pub fn draft_about_changes(&self, worker: SessionId, helper: Helper) -> Answer<Draft> {
        self.ask_for(move |core, answer| core.draft_about_changes(worker, helper, answer))
    }

    /// Ends every agent and terminal, and waits for them up to `limit`. False if some are left
    /// then. An agent that does not end when it is asked to is killed after five seconds, so a
    /// shorter limit can leave it behind.
    pub fn quit(&self, limit: Duration) -> bool {
        self.inbox.put(Core::quit);
        let ended = self.ended.lock().unwrap_or_else(PoisonError::into_inner);
        ended.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Disconnected)
    }

    /// Asks for something that takes a while to find out.
    fn ask_for<T: Send + 'static>(
        &self,
        question: impl FnOnce(&mut Core, Sender<T>) + Send + 'static,
    ) -> Answer<T> {
        let (sender, answer) = Answer::later();
        self.inbox.put(move |core| question(core, sender));
        answer
    }

    fn ask<T: Send + 'static>(
        &self,
        question: impl FnOnce(&Core) -> Result<T, Refused> + Send + 'static,
    ) -> Answer<T> {
        let (sender, answer) = Answer::later();
        self.inbox.put(move |core| {
            let _ = sender.try_send(question(core));
        });
        answer
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.quit(PATIENCE);
    }
}
