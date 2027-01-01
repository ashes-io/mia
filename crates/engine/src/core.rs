use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs, mem,
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use jiff::Timestamp;
use mia_agents::{Agent, Speaker, Tap};
use mia_bridge::{Ask, Bridge, Call, HookInput, Request};
use mia_browser::Browser;
use mia_domain::{
    AgentId, AgentSettings, BrowserSettings, Command, Delivery, Limits, Live, MissionId,
    MissionSettings, NoReport, NoticeSettings, Profile, ProjectId, Refused, Session, SessionId,
    SessionState, TemplateSettings, UserSettings, Workbench,
};
use mia_keyring::Keyring;
use mia_language::Language;
use mia_memory::MemoryStore;
use mia_store::Position;
use mia_terminal::Terminal;
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    automations::Errands,
    drafts::{DRAFTS, Drafts},
    engine::{News, Page},
    follower::Feed,
    ledger::{Ledger, Saved},
    memory::MemoryVersions,
    programs::Program,
    staff::Staffing,
    worktrees::Worktrees,
};

/// Everything the engine is doing. It belongs to one thread, on which all of its methods run, so
/// they see and change it without locks. The methods for each kind of thing are in the module of
/// that name.
///
/// A method changes the [`Ledger`] and never touches the world outside by itself. It leaves that
/// to [`after_saving`](Self::after_saving) or [`in_background`](Self::in_background), which wait
/// until the change is on the disk.
pub struct Core {
    pub ledger: Ledger,
    /// Those that mia knows.
    pub agents: Vec<Arc<dyn Agent>>,
    pub bridge: Arc<Bridge>,
    pub browser: Arc<Browser>,
    /// The program that has the commands `mcp` and `hook`.
    pub program: PathBuf,
    /// Where each session has a folder for its agent's files.
    pub private: PathBuf,
    /// For the user's own programs.
    pub environment: Vec<(OsString, OsString)>,
    pub keyring: Arc<dyn Keyring>,
    pub worktrees: Worktrees,
    /// Where the scripts of workflows are that are kept for all projects.
    pub workflows: PathBuf,
    /// Every agent's program from its start until it is gone.
    pub programs: HashMap<SessionId, Program>,
    /// What goes on in the sessions that have had a program since the engine started.
    pub lives: HashMap<SessionId, Live>,
    /// What was said between mia and the programs of these sessions. `None` if nobody listens in.
    pub taps: Option<HashMap<SessionId, Tap>>,
    /// Terminals whose agents have ended while mia was quitting.
    pub leaving: Vec<Arc<Terminal>>,
    pub errands: Errands,
    pub drafts: Drafts,
    pub staffing: Staffing,
    /// The missions whose scripts run just now, or have come to their end.
    pub scripts: HashSet<MissionId>,
    /// Finished workers whose changes were explicitly handed to the user (via `ask_user`,
    /// `Deed::Discuss`, `Deed::SendBack`, a closed PR, or direct user prompts on the worker).
    pub escalated_landings: HashSet<SessionId>,
    /// Monotonic revision numbers for shared bot and project memory buckets.
    pub memory_versions: MemoryVersions,
    /// Dedicated independent canonical memory database (`<data>/memory/memory.db`).
    pub memory: Arc<MemoryStore>,
    pub inbox: Inbox,
    pub clock: Clock,
    pub lookers_on: LookersOn,
    pub after_saving: Vec<Box<dyn FnOnce() + Send>>,
    /// Those who wait to hear that what they wanted is saved.
    pub receipts: Vec<Receipt>,
    /// Something has changed that may let a session go on.
    pub stirred: bool,
    /// The projects in which something has begun by itself, the one with the latest beginning
    /// last. The others go first when there is a place again.
    pub turns: Vec<Option<ProjectId>>,
    /// When the next session, or the next mission that could not join something, has waited long
    /// enough.
    pub due: Option<Timestamp>,
    /// When the missions that could not join something try it again.
    pub joins_due: HashMap<MissionId, Timestamp>,
    /// When the next question has been open for too long.
    pub answers_due: Option<Timestamp>,
    pub quitting: bool,
}

pub type Clock = Box<dyn Fn() -> Timestamp + Send>;

pub type Receipt = async_channel::Sender<Result<(), Refused>>;

/// Work for the engine's thread.
type Task = Box<dyn FnOnce(&mut Core) + Send>;

/// How the rest of the world reaches the engine's thread.
#[derive(Clone)]
pub struct Inbox(mpsc::Sender<Task>);

impl Inbox {
    pub fn new() -> (Self, mpsc::Receiver<Task>) {
        let (sender, tasks) = mpsc::channel();
        (Self(sender), tasks)
    }

    /// Never blocks. After the engine has ended this does nothing.
    pub fn put(&self, task: impl FnOnce(&mut Core) + Send + 'static) {
        let _ = self.0.send(Box::new(task));
    }
}

/// Everyone who follows something, and what they have not been told yet.
#[derive(Default)]
pub struct LookersOn {
    workbench: Vec<Feed<Arc<Workbench>>>,
    /// Someone has not seen the workbench at all yet.
    unseen: bool,
    sessions: HashMap<SessionId, Vec<Feed<News>>>,
    new: Vec<(SessionId, Feed<News>)>,
    /// Sessions in which something other than the transcript has changed.
    pub stale: HashSet<SessionId>,
}

/// The most tasks that are done before their outcome is saved and shown.
const BATCH: usize = 1000;

/// How long to wait before trying again to save what could not be saved.
const SAVE_AGAIN: Duration = Duration::from_secs(1);

/// The longest time without a look at the clock while something is due: the clock may be set, and
/// the computer may sleep.
const LOOK_AT_CLOCK: Duration = Duration::from_secs(30);

/// How many entries of a transcript a new follower gets to see at once.
const FIRST_PAGE: u32 = 100;

impl Core {
    pub fn run(mut self, tasks: &mpsc::Receiver<Task>) {
        self.settle();
        while !(self.quitting && self.is_alone() && !self.ledger.has_changes()) {
            let first = match self.patience() {
                Some(patience) => tasks.recv_timeout(patience).ok(),
                None => tasks.recv().ok(),
            };
            let more = tasks.try_iter().take(BATCH);
            for task in first.into_iter().chain(more) {
                task(&mut self);
            }
            self.look_at_the_clock();
            self.settle();
        }
        // Something that ignores the end of its terminal would outlive mia.
        for terminal in self.leaving {
            terminal.stop(Duration::ZERO);
            terminal.wait();
        }
    }

    /// Whether nothing runs that mia has started.
    fn is_alone(&self) -> bool {
        self.programs.is_empty()
            && self.drafts.open.is_empty()
            && self.worktrees.is_idle()
            && self.staffing.is_idle()
            && self.scripts.is_empty()
    }

    /// How long to wait for the next task at most. `None` is as long as it takes.
    fn patience(&self) -> Option<Duration> {
        if self.ledger.has_changes() {
            return Some(SAVE_AGAIN);
        }
        let programs = self.programs.values();
        let due = [
            self.due,
            self.answers_due,
            self.worktrees.next_patience(),
            self.next_due(),
            self.next_review(),
            programs.filter_map(|program| program.reacts_by).min(),
        ];
        let due = due.into_iter().flatten().min()?;
        let left = due.duration_since(self.now());
        Some(Duration::try_from(left).map_or(Duration::ZERO, |left| left.min(LOOK_AT_CLOCK)))
    }

    /// Lets go on what only had to wait for its time.
    fn look_at_the_clock(&mut self) {
        let now = self.now();
        if [self.due, self.answers_due]
            .iter()
            .flatten()
            .any(|due| *due <= now)
        {
            self.stirred = true;
            // Nothing that mia knows has changed, but it means something else now.
            self.lookers_on.unseen = true;
        }
        let sessions = self.ledger.workbench().sessions.iter();
        let waits = sessions.filter_map(|session| session.state.waits_until(now));
        let joins = self.joins_due.values().filter(|due| **due > now).copied();
        self.due = waits.chain(joins).min();
        self.look_for_the_silent();
        self.run_what_is_due();
        self.look_at_changes();
        self.look_at_pull_requests();
    }

    /// Follows up on what has happened: starts what can start now, saves everything, and only
    /// then lets the world know.
    fn settle(&mut self) {
        self.do_what_waited();
        while mem::take(&mut self.stirred) {
            self.go_on();
        }
        match self.ledger.commit() {
            Ok(saved) => {
                mem::take(&mut self.after_saving)
                    .into_iter()
                    .for_each(|deed| deed());
                self.show(saved);
                self.answer_receipts(&Ok(()));
            }
            Err(error) => {
                eprintln!("Mia cannot save: {error}");
                self.answer_receipts(&Err(Refused::NotSaved(error.to_string())));
            }
        }
    }

    fn answer_receipts(&mut self, answer: &Result<(), Refused>) {
        for receipt in self.receipts.drain(..) {
            let _ = receipt.try_send(answer.clone());
        }
    }

    /// Does something outside as soon as all that has changed so far is saved. It runs on the
    /// engine's thread, so it must not block.
    pub fn after_saving(&mut self, deed: impl FnOnce() + Send + 'static) {
        self.after_saving.push(Box::new(deed));
    }

    /// Does work that can take a while on a thread of its own, once all that has changed so far
    /// is saved. `then` gets what came of it, back on the engine's thread.
    pub fn in_background<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        let inbox = self.inbox.clone();
        self.after_saving(move || {
            thread::spawn(move || {
                let outcome = work();
                inbox.put(move |core| then(core, outcome));
            });
        });
    }

    pub fn command(&mut self, command: Command, receipt: Receipt) {
        let outcome = if self.quitting {
            Err(Refused::Quitting)
        } else {
            match command {
                Command::Session(command) => self.session_command(command),
                Command::Bot(command) => self.bot_command(command),
                Command::Item(command) => self.item_command(command),
                Command::Changes { worker, deed } => {
                    return self.deal_with_changes(worker, deed, receipt);
                }
                Command::Chain(command) => self.chain_command(command),
                Command::Mission(command) => return self.mission_command(command, receipt),
                Command::Post {
                    mission,
                    words,
                    names,
                    answers,
                } => self.post_as_user(mission, words, names, answers),
                Command::Proposal(command) => return self.proposal_command(command, receipt),
                Command::Message(command) => self.message_command(command),
                Command::Project(command) => self.project_command(command),
                Command::Automation(command) => self.automation_command(command),
                Command::Memory(command) => self.memory_command(command),
                Command::Set { name, value } => self.set(name, value),
                Command::KeepPicture { id, picture } => {
                    let kept = self.ledger.keep_picture(id, &picture);
                    kept.map_err(|error| Refused::NotWritten(error.to_string()))
                }
                // The data is open. What could not be saved is tried again after every command.
                Command::Retry => Ok(()),
            }
        };
        self.acknowledge(outcome, receipt);
    }

    /// Says what came of a command: at once if it was refused, and else when all is saved.
    pub fn acknowledge(&mut self, outcome: Result<(), Refused>, receipt: Receipt) {
        match outcome {
            Ok(()) => self.receipts.push(receipt),
            refused => {
                let _ = receipt.try_send(refused);
            }
        }
    }

    fn set(&mut self, name: String, value: Value) -> Result<(), Refused> {
        fn check<T: DeserializeOwned>(value: &Value) -> Result<(), Refused> {
            T::deserialize(value)
                .map(drop)
                .map_err(|error| Refused::WrongSetting(error.to_string()))
        }
        match &*name {
            Limits::NAME => check::<Limits>(&value)?,
            AgentSettings::NAME => check::<AgentSettings>(&value)?,
            BrowserSettings::NAME => check::<BrowserSettings>(&value)?,
            MissionSettings::NAME => check::<MissionSettings>(&value)?,
            NoticeSettings::NAME => check::<NoticeSettings>(&value)?,
            TemplateSettings::NAME => check::<TemplateSettings>(&value)?,
            UserSettings::NAME => check::<UserSettings>(&value)?,
            _ => {}
        }
        let is_for_the_browser = name == BrowserSettings::NAME;
        let is_for_agents = name == AgentSettings::NAME;
        let is_for_templates = name == TemplateSettings::NAME;
        self.ledger.set(name, value);
        if is_for_the_browser {
            self.set_up_browser();
        }
        if is_for_agents {
            self.resume_helpers();
            self.let_the_blocked_end();
        }
        if is_for_templates {
            for program in self.programs.values_mut() {
                program.outdated = true;
            }
        }
        self.stirred = true;
        Ok(())
    }

    /// Has the browser follow its settings, from its next start on.
    fn set_up_browser(&self) {
        let BrowserSettings { program, mirror } = self.setting(BrowserSettings::NAME);
        self.browser.programs().choose(program);
        self.browser.programs().use_mirror(mirror);
    }

    /// A part of the settings, or its defaults if it was never set.
    pub fn setting<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        let value = self.ledger.workbench().settings.get(name);
        value
            .and_then(|value| T::deserialize(value).ok())
            .unwrap_or_default()
    }

    /// The language in which mia speaks with the user, by its own name.
    pub fn language(&self) -> &'static str {
        Language::of_user(self.ledger.workbench()).language_name()
    }

    /// Something that an agent wants of mia.
    pub fn asked(&mut self, Request { session, ask }: Request) {
        match ask {
            Ask::Call(Call::Page(call), responder) => self.use_browser(session, call, responder),
            Ask::Call(call, responder) => self.call(session, call, responder),
            Ask::Hook(input, responder) | Ask::WaitingHook(input, responder) => {
                let HookInput { event, input: told } = &input;
                let tap = self.tap(session);
                tap.hear(Speaker::Agent, || format!("hook {event}: {told}"));
                self.hook(session, input, responder);
            }
        }
    }

    /// Listens in on the program of a session, if somebody wants that.
    pub fn tap(&mut self, session: SessionId) -> Tap {
        let taps = self.taps.as_mut();
        let tap = taps.map(|taps| taps.entry(session).or_insert_with(Tap::open));
        tap.cloned().unwrap_or_default()
    }

    pub fn follow_workbench(&mut self, feed: Feed<Arc<Workbench>>) {
        self.lookers_on.workbench.push(feed);
        self.lookers_on.unseen = true;
    }

    pub fn follow_session(&mut self, session: SessionId, feed: Feed<News>) {
        self.lookers_on.new.push((session, feed));
    }

    /// Tells everyone who looks on what has changed for them.
    fn show(&mut self, saved: Saved) {
        if saved.workbench || mem::take(&mut self.lookers_on.unseen) {
            let workbench = self.ledger.workbench();
            let tell = |feed: &Feed<_>| feed.tell(|news| *news = Some(workbench.clone()));
            self.lookers_on.workbench.retain(tell);
            // Those who follow a session that was deleted learn that there is nothing to come.
            let exists = |id: &SessionId, _: &mut _| workbench.session(*id).is_some();
            self.lookers_on.sessions.retain(exists);
        }

        let mut events = HashMap::<_, Vec<_>>::new();
        for (session, event) in saved.events {
            events.entry(session).or_default().push(event);
        }
        let mut changed = mem::take(&mut self.lookers_on.stale);
        changed.extend(events.keys());
        for session in changed {
            let Some(feeds) = self.lookers_on.sessions.get_mut(&session) else {
                continue;
            };
            let events = events.remove(&session).unwrap_or_default();
            let live = self.lives.get(&session).cloned().unwrap_or_default();
            let program = self.programs.get(&session);
            let terminal = program.and_then(|program| program.terminal.clone());
            feeds.retain(|feed| {
                feed.tell(|news| {
                    let news = news.get_or_insert_default();
                    news.events.extend_from_slice(&events);
                    news.live.clone_from(&live);
                    news.terminal.clone_from(&terminal);
                })
            });
        }

        // They come last, so that what is in the page is not told to them once more.
        for (session, feed) in mem::take(&mut self.lookers_on.new) {
            let Ok(page) = self.page(session, None, FIRST_PAGE) else {
                continue;
            };
            let program = self.programs.get(&session);
            let first = News {
                events: page.events,
                earlier: page.earlier,
                live: self.lives.get(&session).cloned().unwrap_or_default(),
                terminal: program.and_then(|program| program.terminal.clone()),
            };
            feed.tell(|news| *news = Some(first));
            let feeds = self.lookers_on.sessions.entry(session).or_default();
            feeds.push(feed);
        }
    }

    pub fn page(
        &self,
        session: SessionId,
        before: Option<Position>,
        limit: u32,
    ) -> Result<Page, Refused> {
        if self.ledger.workbench().session(session).is_none() {
            return Err(Refused::Gone);
        }
        let page = self.ledger.transcript(session, before, limit);
        page.map_err(|error| error.to_string())
            .and_then(|page| {
                let events = page.events.into_iter().map(serde_json::from_value);
                Ok(Page {
                    events: events
                        .collect::<Result<_, _>>()
                        .map_err(|e| e.to_string())?,
                    earlier: page.earlier,
                })
            })
            .map_err(Refused::Unreadable)
    }

    /// Ends every program and refuses all that would start another.
    pub fn quit(&mut self) {
        self.quitting = true;
        self.errands.cancel();
        self.drafts
            .open
            .values()
            .for_each(mia_domain::Cancel::cancel);
        self.worktrees.cancel();
        self.staffing.cancel();
        let sessions: Vec<_> = self.programs.keys().copied().collect();
        for session in sessions {
            self.end_program(session, false);
        }
    }

    /// Puts in order what the last run of mia left behind when it ended, however it did.
    pub fn recover(&mut self) -> Result<(), mia_store::Error> {
        let _ = fs::remove_dir_all(self.private.join(DRAFTS));
        self.set_up_browser();
        let now = self.now();
        let messages = self.ledger.workbench().messages.iter();
        let in_doubt: Vec<_> = messages
            .filter(|message| message.delivery == Delivery::HandedOver)
            .map(|message| message.id)
            .collect();
        self.advance(&in_doubt, Delivery::Unconfirmed);

        let sessions = self.ledger.workbench().sessions.iter();
        for id in sessions.map(|session| session.id).collect::<Vec<_>>() {
            let keeps_failing = self.known(id).is_ok_and(Session::keeps_failing);
            if self.known(id).is_ok_and(|it| it.state.has_program())
                && let Ok(session) = self.existing(id)
            {
                session.program_ended(now);
            }
            // No page outlives mia.
            self.look_at_pages(id);
            // An interrupted worker can go on. Of any other, nobody would ever hear again.
            if let Ok(worker) = self.known(id)
                && worker.state == (SessionState::Stopped { interrupted: false })
                && !self.is_awaiting_something(worker)
            {
                let (why, words) = match keeps_failing {
                    true => (NoReport::KeepsFailing, "Its turns kept failing."),
                    false => (NoReport::MiaEnded, "Mia ended while it did nothing."),
                };
                self.give_up(id, why, words);
            }
            // Others may have done something in the worktree since, or merged what is there.
            if let Ok(worker) = self.known(id)
                && worker.verdict.is_some()
                && let Some(worktree) = &worker.worktree
                && worktree.path.exists()
            {
                self.tidy_up(id);
            }
        }
        self.recover_runs();
        self.look_for_leftovers();
        self.stirred = true;
        self.ledger.commit().map(drop)
    }

    pub fn agent(&self, id: &AgentId) -> Option<(Arc<dyn Agent>, Profile)> {
        all_agents(&self.agents, &self.setting(AgentSettings::NAME))
            .into_iter()
            .find_map(|agent| {
                let profile = agent.profile();
                (profile.id == *id).then_some((agent, profile))
            })
    }

    pub fn now(&self) -> Timestamp {
        (self.clock)()
    }
}

/// The agents that mia knows, and after them those that the user has added.
pub fn all_agents(known: &[Arc<dyn Agent>], settings: &AgentSettings) -> Vec<Arc<dyn Agent>> {
    let custom = settings.custom.iter().cloned();
    let custom = custom.map(|agent| Arc::from(mia_agents::custom(agent)));
    known.iter().cloned().chain(custom).collect()
}

/// An id that nothing else has.
pub fn new_id<T: From<Uuid>>() -> T {
    Uuid::now_v7().into()
}
