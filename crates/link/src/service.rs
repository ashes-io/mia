#[cfg(feature = "browser")]
mod browser;

use std::{
    cell::Cell,
    collections::BTreeMap,
    io, mem,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    AgentId, AutomationId, BotFile, ChangedFile, Command, ConnectError, Event, FolderListing,
    Installation, KeptWorkflow, Loss, ModelSpec, Picture, PictureId, Position, Profile, ProjectId,
    Refused, Review, Run, Secret, SessionId, SessionInstructions, Space, Trouble, Workbench,
    Written,
};
use mia_models::{Draft, Helper};
use mia_news::{Answer, Feed, Follower, News, Page};
use mia_terminal::{Mirror, Terminal};
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

#[cfg(feature = "browser")]
pub use self::browser::Browsing;
use crate::{
    Build, Called, Caller, Reply, call,
    frames::{Frame, Frames, MEETING, Number, Voice},
    hearing::{Again, Hearing, Once},
    meeting::Purpose,
    questions::{Ask, GiveSecret, Question, Remark, SecretFrame, Seen, SessionNews, TerminalNews},
};

/// The service as a window knows it. Dropping this closes the window for the service.
///
/// All methods return at once. The followers go on when the service was gone and is found again:
/// that of the workbench tells how things are then, and that of a session goes on after the last
/// entry it has told.
pub struct Service(Arc<Line>);

/// Whether the service is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Presence {
    Here,
    /// It went without a goodbye, and is being started again.
    Gone,
    /// It cannot be started or found, for this reason. [`Service::try_again`] has another go.
    Failed(String),
    /// A remote service refused or could not be verified. [`Service::try_again`] has another go.
    ConnectFailed(ConnectError),
    /// A service of another build has taken over, and this window cannot speak to it.
    Replaced(Build),
    /// It has said goodbye. Nothing comes any more.
    Ended,
}

/// What this end knows of the other.
pub(crate) struct Line {
    is_remote: bool,
    #[cfg_attr(
        not(feature = "browser"),
        expect(dead_code, reason = "only pages need it")
    )]
    may_share: bool,
    #[cfg_attr(
        not(feature = "browser"),
        expect(dead_code, reason = "only pages need it")
    )]
    dial_page: DialPage,
    talk: Mutex<Talk>,
    /// Apart from `talk`, which somebody holds for as long as it takes to say something.
    course: Mutex<Course>,
    /// Rings when there is another wish.
    bell: Condvar,
    presence: Mutex<(Presence, Vec<Feed<Presence>>)>,
    waiting: Mutex<(usize, Vec<Feed<usize>>)>,
    clock_offset: Mutex<SignedDuration>,
}

/// Where the thread that listens is to go on.
struct Course {
    wish: Wish,
    /// To hang up on.
    voice: Option<Arc<Voice>>,
}

pub(crate) enum DialError {
    Transient,
    Fatal(String),
    FatalConnect(ConnectError),
}

type DialPage = Box<dyn Fn() -> io::Result<Caller> + Send + Sync>;
type Reconnect = Box<dyn Fn(&Line) -> Result<Called, DialError> + Send>;

struct Talk {
    /// `None` while nobody is there.
    voice: Option<Arc<Voice>>,
    asked: BTreeMap<Number, Asked>,
    last: Number,
    /// Nobody will be there any more.
    is_over: bool,
}

struct Asked {
    /// To be asked again when the service is back.
    question: Option<Question>,
    /// Answered once and then removed, even when kept across a break.
    is_once: bool,
    hearing: Box<dyn Hearing>,
}

#[derive(PartialEq)]
enum Wish {
    None,
    TryAgain,
    Close,
}

type Hear = Box<dyn Fn(Value, Reply) + Send>;

impl Service {
    pub(crate) fn open(
        caller: Caller,
        revive: impl Fn() -> io::Result<()> + Send + 'static,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Self> {
        let (run, build) = (caller.run.clone(), caller.build.clone());
        let may_share = caller.may_share;
        let page_run = run.clone();
        let page_build = build.clone();
        let dial_page: DialPage = Box::new(move || {
            let run = page_run.as_deref().ok_or(io::ErrorKind::NotFound)?;
            match call(run, &page_build)? {
                Called::Service(caller) if may_share => Ok(caller),
                Called::Service(caller) => Ok(caller.as_from_afar()),
                Called::Nobody | Called::Other(_) => Err(io::ErrorKind::NotFound.into()),
            }
        });
        let reconnect: Reconnect = Box::new(move |line| {
            revive().map_err(|error| DialError::Fatal(error.to_string()))?;
            let run = run.as_deref().ok_or_else(|| {
                DialError::Fatal(io::Error::from(io::ErrorKind::NotFound).to_string())
            })?;
            let begun = Instant::now();
            loop {
                match call(run, &build).map_err(|error| DialError::Fatal(error.to_string()))? {
                    Called::Nobody if begun.elapsed() < MEETING && !line.is_to_close() => {
                        thread::sleep(PAUSE);
                    }
                    called => return Ok(called),
                }
            }
        });
        Self::start(
            caller,
            Purpose::Window,
            false,
            may_share,
            dial_page,
            reconnect,
            hear,
        )
    }

    pub(crate) fn open_remote(
        caller: Caller,
        purpose: Purpose,
        dial_page: DialPage,
        reconnect: Reconnect,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Self> {
        Self::start(caller, purpose, true, false, dial_page, reconnect, hear)
    }

    pub(crate) fn open_remote_waiting(
        initial_failure: Option<ConnectError>,
        purpose: Purpose,
        dial_page: DialPage,
        reconnect: Reconnect,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Self> {
        let initial_presence = match &initial_failure {
            Some(err) => Presence::ConnectFailed(err.clone()),
            None => Presence::Gone,
        };
        let line = Arc::new(Line {
            is_remote: true,
            may_share: false,
            dial_page,
            talk: Mutex::new(Talk {
                voice: None,
                asked: BTreeMap::new(),
                last: 0,
                is_over: false,
            }),
            course: Mutex::new(Course {
                wish: Wish::None,
                voice: None,
            }),
            bell: Condvar::new(),
            presence: Mutex::new((initial_presence, Vec::new())),
            waiting: Mutex::new((0, Vec::new())),
            clock_offset: Mutex::new(SignedDuration::ZERO),
        });
        let listener = Listener {
            line: line.clone(),
            purpose,
            reconnect,
            hear: Box::new(hear),
            pause: Cell::default(),
        };
        let thread = thread::Builder::new().name("service".into());
        thread.spawn(move || listener.listen_from_away(initial_failure))?;
        Ok(Self(line))
    }

    fn start(
        caller: Caller,
        purpose: Purpose,
        is_remote: bool,
        may_share: bool,
        dial_page: DialPage,
        reconnect: Reconnect,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Self> {
        let (voice, frames) = caller.begin(&purpose)?;
        let line = Arc::new(Line {
            is_remote,
            may_share,
            dial_page,
            talk: Mutex::new(Talk {
                voice: Some(voice.clone()),
                asked: BTreeMap::new(),
                last: 0,
                is_over: false,
            }),
            course: Mutex::new(Course {
                wish: Wish::None,
                voice: Some(voice),
            }),
            bell: Condvar::new(),
            presence: Mutex::new((Presence::Here, Vec::new())),
            waiting: Mutex::new((0, Vec::new())),
            clock_offset: Mutex::new(SignedDuration::ZERO),
        });
        let listener = Listener {
            line: line.clone(),
            purpose,
            reconnect,
            hear: Box::new(hear),
            pause: Cell::default(),
        };
        let thread = thread::Builder::new().name("service".into());
        thread.spawn(move || listener.listen(frames))?;
        Ok(Self(line))
    }

    /// How the service stands right now.
    pub fn current_presence(&self) -> Presence {
        lock(&self.0.presence).0.clone()
    }

    /// Follows whether the service is there.
    pub fn presence(&self) -> Follower<Presence> {
        let (feed, follower) = Feed::new();
        let mut presence = lock(&self.0.presence);
        feed.tell(|news| *news = Some(presence.0.clone()));
        presence.1.push(feed);
        follower
    }

    /// Follows how many things from the user wait to go out once the connection is back.
    pub fn waiting(&self) -> Follower<usize> {
        let (feed, follower) = Feed::new();
        let mut waiting = lock(&self.0.waiting);
        feed.tell(|news| *news = Some(waiting.0));
        waiting.1.push(feed);
        follower
    }

    /// How far ahead of this window's clock the service's clock is.
    pub fn clock_offset(&self) -> SignedDuration {
        *lock(&self.0.clock_offset)
    }

    /// Looks for the service at once: after that has [failed](Presence::Failed), instead of waiting
    /// any longer, or because the network is another one now. Then the connection there is may be
    /// dead without anybody knowing, so it is hung up.
    pub fn try_again(&self) {
        self.0.wish(Wish::TryAgain);
    }

    /// Follows everything mia knows, or why it knows nothing.
    pub fn workbench(&self) -> Follower<Result<Arc<Workbench>, Trouble>> {
        let mut known = Arc::<Workbench>::default();
        let line = Arc::downgrade(&self.0);
        self.0.follow(Question::Workbench, move |said, feed| {
            let (service_now, edits) = match serde_json::from_slice(said) {
                Ok(Seen::Trouble(trouble)) => return feed.tell(|news| *news = Some(Err(trouble))),
                Ok(Seen::Anew(service_now, edits)) => {
                    known = Arc::default();
                    (service_now, edits)
                }
                Ok(Seen::Changed(service_now, edits)) => (service_now, edits),
                Err(_) => return false,
            };
            if let Some(line) = line.upgrade() {
                *lock(&line.clock_offset) = service_now.duration_since(Timestamp::now());
            }
            edits.apply(Arc::make_mut(&mut known));
            feed.tell(|news| *news = Some(Ok(known.clone())))
        })
    }

    /// Follows one session closely: what is said in it, and what goes on at this moment. Its
    /// terminal can be used like one whose program runs here.
    pub fn session(&self, session: SessionId) -> Follower<News> {
        let mut last = None::<Event>;
        let mut has_begun = false;
        let mut shown = None::<(Uuid, Arc<Terminal>, Mirror)>;
        let line = Arc::downgrade(&self.0);
        self.0.follow(Ask::Session(session), move |said, feed| {
            if let Some(TerminalNews { terminal, news }) = TerminalNews::read(said) {
                if shown.as_ref().is_none_or(|(name, ..)| *name != terminal) {
                    let line = line.clone();
                    let (it, mirror) = Terminal::mirror(move |act| {
                        if let Some(line) = line.upgrade() {
                            line.say(&Question::Act(terminal, act));
                        }
                    });
                    shown = Some((terminal, Arc::new(it), mirror));
                }
                if let Some((.., mirror)) = &shown {
                    mirror.show(news);
                }
                return feed.is_followed();
            }

            let Ok(mut said) = serde_json::from_slice::<SessionNews>(said) else {
                return false;
            };
            if said.are_first
                && let Some(last) = &last
                && let Some(place) = said.events.iter().rposition(|event| event == last)
            {
                said.events.drain(..=place);
            }
            if let Some(event) = said.events.last() {
                last = Some(event.clone());
            }
            shown.take_if(|(name, ..)| Some(*name) != said.terminal);
            let terminal = shown.as_ref().map(|(_, terminal, _)| terminal.clone());
            let is_first = !mem::replace(&mut has_begun, true);
            feed.tell(|news: &mut Option<News>| {
                let news = news.get_or_insert_default();
                if is_first {
                    news.earlier = said.earlier;
                }
                news.events.append(&mut said.events);
                news.live = said.live;
                news.terminal = terminal;
            })
        })
    }

    /// Follows what a worker has changed.
    pub fn review(&self, worker: SessionId) -> Follower<Result<Review, Refused>> {
        self.0.follow(Ask::Review(worker), last)
    }

    /// Has the engine do something. If the service goes away meanwhile, nobody knows whether it
    /// has done it, and the answer says so. On a remote connection, commands wait across a break
    /// and go out once under their own identifier when the line is back.
    pub fn send(&self, command: impl Into<Command>) -> Answer<()> {
        let command = command.into();
        if self.0.is_remote && command != Command::Retry {
            let ask = Ask::DoOnce {
                id: Uuid::new_v4(),
                command,
            };
            return self.0.ask_once_across_breaks(ask);
        }
        self.0.ask(Ask::Do(command), Refused::Unknown)
    }

    /// All lines of a changed file as one hunk of a unified diff.
    pub fn compare(&self, worker: SessionId, file: ChangedFile) -> Answer<String> {
        self.look(Ask::Compare { worker, file })
    }

    /// What would be lost if the changes of a worker were discarded.
    pub fn loss(&self, worker: SessionId) -> Answer<Loss> {
        self.look(Ask::Loss(worker))
    }

    /// Up to `limit` entries of a transcript that come before others.
    pub fn earlier(&self, session: SessionId, before: Position, limit: u32) -> Answer<Page> {
        self.look(Ask::Earlier {
            session,
            before,
            limit,
        })
    }

    /// The last runs of an automation, up to `limit`, the newest first.
    pub fn runs(&self, automation: AutomationId, limit: u32) -> Answer<Vec<Run>> {
        self.look(Ask::Runs { automation, limit })
    }

    /// What is in the files of a bot now, as seen from this space.
    pub fn files(&self, space: Space) -> Answer<Vec<(BotFile, Written)>> {
        self.look(Ask::Files(space))
    }

    /// What is in a project's shared memory files right now.
    pub fn project_files(&self, project: ProjectId) -> Answer<Vec<(BotFile, Written)>> {
        self.look(Ask::ProjectFiles(project))
    }

    /// Runs offline bilingual hybrid memory search across authorized scopes.
    pub fn search_memory(
        &self,
        query: mia_domain::MemoryQuery,
    ) -> Answer<Vec<mia_domain::MemoryHit>> {
        self.look(Ask::SearchMemory(query))
    }

    /// Lists structured memory records matching `filter` from the dedicated memory store.
    pub fn list_memory(
        &self,
        filter: mia_domain::MemoryFilter,
    ) -> Answer<Vec<mia_domain::MemoryRecord>> {
        self.look(Ask::ListMemory(filter))
    }

    /// The exact startup instructions and Mia tools of a session.
    pub fn instructions(&self, session: SessionId) -> Answer<SessionInstructions> {
        self.look(Ask::Instructions(session))
    }

    /// The workflow scripts kept for a bot in this space.
    pub fn workflows(&self, space: Space) -> Answer<Vec<KeptWorkflow>> {
        self.look(Ask::Workflows(space))
    }

    /// Saves a workflow script in `.mia/workflows` of the space's project, or for all projects.
    pub fn keep_workflow(&self, space: Space, name: String, script: String) -> Answer<()> {
        self.0.ask(
            Ask::KeepWorkflow {
                space,
                name,
                script,
            },
            Refused::Unknown,
        )
    }

    /// Keeps a picture with a session, so that the user can speak of it there. Returns its file on
    /// the machine of the service.
    pub fn keep_picture(
        &self,
        session: SessionId,
        id: PictureId,
        picture: Picture,
    ) -> Answer<PathBuf> {
        let keep = Ask::KeepPicture {
            session,
            id,
            picture,
        };
        self.0.ask(keep, Refused::Unknown)
    }

    /// A picture that was kept with a session or, without one, one of the user's own.
    pub fn picture(&self, session: Option<SessionId>, id: PictureId) -> Answer<Picture> {
        self.look(Ask::Picture { session, id })
    }

    /// Keeps a non-image file from another computer with `session` and returns its path on the
    /// service's machine.
    pub fn keep_file(
        &self,
        session: Option<SessionId>,
        name: String,
        content: Vec<u8>,
    ) -> Answer<PathBuf> {
        self.0.ask(
            Ask::KeepFile {
                session,
                name,
                content,
            },
            Refused::Unknown,
        )
    }

    /// Lists a folder on the service's machine, expanding `~` to the service's home folder.
    pub fn list_folder(&self, path: Option<PathBuf>) -> Answer<FolderListing> {
        self.look(Ask::ListFolder(path))
    }

    /// The files of a project by their paths from its folder, as they are for this session.
    pub fn list_files(
        &self,
        project: ProjectId,
        session: Option<SessionId>,
    ) -> Answer<Vec<String>> {
        self.look(Ask::ListFiles { project, session })
    }

    /// Every agent there is with the present settings, whether it is installed or not.
    pub fn agents(&self) -> Answer<Vec<Profile>> {
        self.look(Ask::Agents)
    }

    /// Asks an agent for its models. It is started for that, which can take seconds.
    pub fn models(&self, agent: AgentId) -> Answer<Vec<ModelSpec>> {
        self.look(Ask::Models(agent))
    }

    /// Looks where the user has an agent.
    pub fn find(&self, agent: AgentId) -> Answer<Installation> {
        self.look(Ask::Find(agent))
    }

    /// Puts the value of a secret environment variable for an agent into the service's keyring.
    pub fn store_variable(&self, agent: AgentId, name: String, secret: Secret) -> Answer<()> {
        self.0
            .give_secret(GiveSecret::Variable { agent, name }, secret)
    }

    /// Removes the value of a secret environment variable for an agent from the service's keyring.
    pub fn delete_variable(&self, agent: AgentId, name: String) -> Answer<()> {
        self.0
            .ask(Ask::DeleteVariable { agent, name }, Refused::Unknown)
    }

    /// Has a helper write a short text for the user.
    pub fn draft(&self, helper: Helper, material: String) -> Answer<Draft> {
        self.look(Ask::Draft { helper, material })
    }

    /// Like `draft`, about the changes of a worker.
    pub fn draft_about_changes(&self, worker: SessionId, helper: Helper) -> Answer<Draft> {
        self.look(Ask::DraftAboutChanges { worker, helper })
    }

    /// Says something that is none of the engine's business. Whoever does not need the reply can
    /// drop it.
    pub fn ask(&self, word: Value) -> Answer<Value> {
        self.0.ask(Question::Word(word), Refused::Unknown)
    }

    /// Closes this window's connection to the service at once, even if another handle has not yet
    /// been dropped.
    pub fn close(&self) {
        self.0.wish(Wish::Close);
    }

    /// Asks something that changes nothing, so it does no harm if the answer is lost.
    fn look<T: DeserializeOwned + Send + 'static>(&self, ask: Ask) -> Answer<T> {
        self.0.ask(ask, Refused::OutOfReach)
    }
}

/// Hears something of which only the last state is of interest.
fn last<T: DeserializeOwned>(said: &[u8], feed: &Feed<T>) -> bool {
    let said = serde_json::from_slice(said);
    said.is_ok_and(|said| feed.tell(|news| *news = Some(said)))
}

impl Drop for Service {
    fn drop(&mut self) {
        self.close();
    }
}

impl Line {
    /// Asks something that is answered once. `lost` is the answer if the service goes away
    /// before it has given one.
    fn ask<T: DeserializeOwned + Send + 'static>(
        &self,
        question: impl Into<Question>,
        lost: Refused,
    ) -> Answer<T> {
        let (sender, answer) = Answer::later();
        self.begin(question.into(), false, Box::new(Once { sender, lost }));
        answer
    }

    /// Asks something that is answered once, keeping it across temporary breaks on a remote line.
    fn ask_once_across_breaks<T: DeserializeOwned + Send + 'static>(
        &self,
        question: impl Into<Question>,
    ) -> Answer<T> {
        let (sender, answer) = Answer::later();
        let mut hearing: Box<dyn Hearing> = Box::new(Once {
            sender,
            lost: Refused::OutOfReach,
        });
        let question = question.into();
        let mut talk = lock(&self.talk);
        if talk.is_over {
            drop(talk);
            hearing.refuse(Some(Refused::OutOfReach));
            return answer;
        }
        talk.last += 1;
        let number = talk.last;
        let _ = talk.send(number, &question);
        talk.leave_unwanted();
        let is_offline = talk.voice.is_none();
        talk.asked.insert(
            number,
            Asked {
                question: Some(question),
                is_once: true,
                hearing,
            },
        );
        let count = talk.waiting_count();
        drop(talk);
        if is_offline {
            self.set_waiting(count);
        }
        answer
    }

    /// Sends a secret one way to the service, unless the line is neither local nor paired and
    /// encrypted.
    fn give_secret<T: DeserializeOwned + Send + 'static>(
        &self,
        give: GiveSecret,
        secret: Secret,
    ) -> Answer<T> {
        let (sender, answer) = Answer::later();
        let mut hearing = Box::new(Once {
            sender,
            lost: Refused::Unknown,
        });
        let mut talk = lock(&self.talk);
        talk.last += 1;
        let number = talk.last;
        match talk.send_secret(number, &give, &secret) {
            Ok(()) => {
                talk.leave_unwanted();
                talk.asked.insert(
                    number,
                    Asked {
                        question: None,
                        is_once: false,
                        hearing,
                    },
                );
            }
            Err(refused) => {
                drop(talk);
                hearing.refuse(Some(refused));
            }
        }
        answer
    }

    /// Asks something that is answered again and again, and has `hear` tell who follows it.
    fn follow<T: Send + 'static>(
        &self,
        question: impl Into<Question>,
        hear: impl FnMut(&[u8], &Feed<T>) -> bool + Send + 'static,
    ) -> Follower<T> {
        let (again, follower) = Again::new(hear);
        self.begin(question.into(), true, Box::new(again));
        follower
    }

    /// Says something that is not answered. If nobody is there, that is lost.
    fn say(&self, it: &Question) {
        let _ = lock(&self.talk).send(0, it);
    }

    fn begin(&self, question: Question, goes_on: bool, mut hearing: Box<dyn Hearing>) {
        let mut talk = lock(&self.talk);
        talk.last += 1;
        let number = talk.last;
        let sent = talk.send(number, &question);
        if goes_on && !talk.is_over || sent.is_ok() {
            talk.leave_unwanted();
            let question = goes_on.then_some(question);
            talk.asked.insert(
                number,
                Asked {
                    question,
                    is_once: false,
                    hearing,
                },
            );
        } else if let Err(refused) = sent {
            hearing.refuse(Some(refused));
        }
    }

    fn wish(&self, wish: Wish) {
        let mut course = lock(&self.course);
        if course.wish != Wish::Close {
            course.wish = wish;
        }
        if let Some(voice) = &course.voice {
            voice.hang_up();
        }
        self.bell.notify_all();
    }

    fn is(&self, now: Presence) {
        let (presence, followers) = &mut *lock(&self.presence);
        *presence = now;
        followers.retain(|it| it.tell(|news| *news = Some(presence.clone())));
    }

    fn set_waiting(&self, now: usize) {
        let (waiting, followers) = &mut *lock(&self.waiting);
        if *waiting != now {
            *waiting = now;
            followers.retain(|it| it.tell(|news| *news = Some(now)));
        }
    }

    pub(crate) fn is_to_close(&self) -> bool {
        lock(&self.course).wish == Wish::Close
    }

    /// Waits for a wish, but not longer than this. Says whether it is to try again, and forgets
    /// that.
    fn is_to_try_again(&self, at_most: Duration) -> bool {
        let course = lock(&self.course);
        let nothing = |course: &mut Course| course.wish == Wish::None;
        let waited = self.bell.wait_timeout_while(course, at_most, nothing);
        let (mut course, _) = waited.unwrap_or_else(PoisonError::into_inner);
        let is_to = course.wish == Wish::TryAgain;
        if is_to {
            course.wish = Wish::None;
        }
        is_to
    }

    /// The service is gone, and with it the answers it owes that cannot be replayed.
    fn lose(&self) {
        let mut talk = lock(&self.talk);
        talk.voice = None;
        let asked = mem::take(&mut talk.asked).into_iter();
        let (stay, mut lost): (BTreeMap<_, _>, BTreeMap<_, _>) =
            asked.partition(|(_, asked)| asked.question.is_some());
        talk.asked = stay;
        let waiting = talk.waiting_count();
        drop(talk);
        self.set_waiting(waiting);
        lost.values_mut().for_each(|it| it.hearing.refuse(None));
    }

    /// Refuses commands that waited for a connection that failed for good.
    fn fail_waiting(&self) {
        let mut talk = lock(&self.talk);
        let mut failed: Vec<_> = talk
            .asked
            .extract_if(.., |_, asked| asked.is_once)
            .map(|(_, asked)| asked)
            .collect();
        drop(talk);
        self.set_waiting(0);
        failed.iter_mut().for_each(|it| it.hearing.refuse(None));
    }

    /// Nothing will come any more.
    fn finish(&self) {
        let mut talk = lock(&self.talk);
        talk.is_over = true;
        let mut left: Vec<_> = mem::take(&mut talk.asked).into_values().collect();
        drop(talk);
        self.set_waiting(0);
        left.iter_mut().for_each(|it| it.hearing.refuse(None));
    }

    /// The service is back, and is asked again what is still of interest. Returns false if the
    /// window has been closed meanwhile, or the network has become another one.
    fn resume(&self, voice: Arc<Voice>) -> bool {
        {
            let mut course = lock(&self.course);
            if course.wish == Wish::Close || self.is_remote && course.wish == Wish::TryAgain {
                return false;
            }
            course.voice = Some(voice.clone());
        }
        let mut talk = lock(&self.talk);
        talk.voice = Some(voice);
        talk.asked
            .retain(|_, asked| asked.is_once || asked.hearing.is_wanted());
        for (number, asked) in &talk.asked {
            if let Some(question) = &asked.question {
                // If it is gone once more, all this begins again.
                let _ = talk.send(*number, question);
            }
        }
        let waiting = talk.waiting_count();
        drop(talk);
        self.set_waiting(waiting);
        true
    }
}

impl Talk {
    fn waiting_count(&self) -> usize {
        self.asked.values().filter(|asked| asked.is_once).count()
    }

    /// Lets the service know of what nobody follows any more.
    fn leave_unwanted(&mut self) {
        let is_unwanted =
            |_: &Number, asked: &mut Asked| !asked.is_once && !asked.hearing.is_wanted();
        let unwanted: Vec<_> = self.asked.extract_if(.., is_unwanted).collect();
        for (number, _) in unwanted {
            let _ = self.send(number, &Question::Enough);
        }
    }

    /// Fails with what is to be said to whoever asks this.
    fn send(&self, number: Number, question: &Question) -> Result<(), Refused> {
        let voice = self.voice.as_ref().ok_or(Refused::OutOfReach)?;
        let frame = Frame::new(number, question).map_err(|_| Refused::NameNotText)?;
        voice.try_send(&frame).map_err(|_| Refused::OutOfReach)
    }

    fn send_secret(
        &self,
        number: Number,
        give: &GiveSecret,
        secret: &Secret,
    ) -> Result<(), Refused> {
        let voice = self.voice.as_ref().ok_or(Refused::OutOfReach)?;
        if !voice.may_carry_secrets() {
            return Err(Refused::NotEncrypted);
        }
        let frame = SecretFrame::frame(number, give, secret).map_err(|_| Refused::NameNotText)?;
        voice.try_send(&frame).map_err(|_| Refused::OutOfReach)
    }
}

/// The thread that listens to the service, and finds it again.
struct Listener {
    line: Arc<Line>,
    /// What every service that it finds is told.
    purpose: Purpose,
    reconnect: Reconnect,
    hear: Hear,
    /// How long it waits before it dials another computer the next time.
    pause: Cell<Duration>,
}

/// How long to wait before looking for a service again that has just been started.
const PAUSE: Duration = Duration::from_millis(20);
/// How long to wait before dialing another computer again that could not be reached: first, and at
/// most.
const REDIAL: Duration = Duration::from_millis(100);
const REDIAL_AT_MOST: Duration = Duration::from_secs(30);

fn longer(pause: Duration) -> Duration {
    (pause * 2).clamp(REDIAL, REDIAL_AT_MOST)
}

impl Listener {
    fn listen_from_away(self, initial_failure: Option<ConnectError>) {
        if let Some(err) = initial_failure
            && self.fail_connect(err).is_none()
        {
            self.line.finish();
            return;
        }
        match self.find() {
            Some(frames) => {
                self.line.is(Presence::Here);
                self.listen(frames);
            }
            None => self.line.finish(),
        }
    }

    fn listen(self, mut frames: Frames) {
        loop {
            let was_meant = self.talk(&mut frames);
            self.line.lose();
            if was_meant && !self.line.is_remote {
                self.line.is(Presence::Ended);
                break;
            }
            if self.line.is_to_close() {
                break;
            }
            self.line.is(Presence::Gone);
            match self.find() {
                Some(found) => frames = found,
                None => break,
            }
            self.line.is(Presence::Here);
        }
        self.line.finish();
    }

    /// Takes in what the service says until it goes. Returns whether it has said goodbye.
    fn talk(&self, frames: &mut Frames) -> bool {
        while let Ok((number, said)) = frames.next() {
            // It was not only let in.
            self.pause.set(Duration::ZERO);
            if number == 0 {
                match serde_json::from_slice(&said) {
                    Ok(Remark::Goodbye) => return true,
                    Ok(Remark::Word { word, said }) => {
                        let line = self.line.clone();
                        let reply = Reply::new(move |reply| {
                            line.say(&Question::Reply { word, reply });
                        });
                        (self.hear)(said, reply);
                    }
                    Err(_) => return false,
                }
                continue;
            }
            // It is taken out meanwhile, so that nobody waits who wants to ask something.
            let asked = lock(&self.line.talk).asked.remove(&number);
            let Some(mut asked) = asked else {
                continue;
            };
            if said.is_empty() {
                continue;
            }
            let is_wanted = asked.hearing.hear(&said);
            let is_once = asked.is_once;
            let goes_on = asked.question.is_some() && !is_once;
            let mut talk = lock(&self.line.talk);
            if is_wanted && goes_on {
                talk.asked.insert(number, asked);
            } else if goes_on {
                let _ = talk.send(number, &Question::Enough);
            }
            let waiting = talk.waiting_count();
            drop(talk);
            if is_once {
                self.line.set_waiting(waiting);
            }
        }
        false
    }

    /// Has the service started or dialed again and goes on with it. `None` if that is not to be.
    fn find(&self) -> Option<Frames> {
        loop {
            self.rest();
            if self.line.is_to_close() {
                return None;
            }
            match (self.reconnect)(&self.line) {
                Ok(Called::Service(caller)) => {
                    if let Ok((voice, frames)) = caller.begin(&self.purpose)
                        && self.line.resume(voice)
                    {
                        return Some(frames);
                    }
                }
                Ok(Called::Other(build)) => {
                    self.line.is(Presence::Replaced(build));
                    return None;
                }
                Ok(Called::Nobody) if !self.line.is_remote => {
                    self.fail("it does not answer".into())?;
                }
                Ok(Called::Nobody) | Err(DialError::Transient) => {}
                Err(DialError::Fatal(reason)) => {
                    self.line.fail_waiting();
                    self.fail(reason)?;
                }
                Err(DialError::FatalConnect(err)) => {
                    self.line.fail_waiting();
                    self.fail_connect(err)?;
                }
            }
        }
    }

    /// Waits before another computer is dialed, longer each time and only until somebody wants it
    /// at once.
    fn rest(&self) {
        let pause = self.pause.get();
        let is_asked = self.line.is_to_try_again(pause);
        if self.line.is_remote {
            self.pause
                .set(if is_asked { REDIAL } else { longer(pause) });
        }
    }

    /// Says what has gone wrong, and waits until the user wants another try.
    fn fail(&self, reason: String) -> Option<()> {
        self.line.is(Presence::Failed(reason));
        self.line.is_to_try_again(Duration::MAX).then_some(())?;
        self.line.is(Presence::Gone);
        Some(())
    }

    /// Says why a remote computer could not be used, and waits until the user tries again.
    fn fail_connect(&self, err: ConnectError) -> Option<()> {
        self.line.is(Presence::ConnectFailed(err));
        self.line.is_to_try_again(Duration::MAX).then_some(())?;
        self.pause.set(Duration::ZERO);
        self.line.is(Presence::Gone);
        Some(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::iter::successors;

    use super::*;

    #[test]
    fn each_pause_is_twice_as_long_up_to_half_a_minute() {
        let pauses = successors(Some(Duration::ZERO), |it| Some(longer(*it)));
        let pauses: Vec<_> = pauses.map(|it| it.as_millis()).take(12).collect();
        assert_eq!(pauses[..5], [0, 100, 200, 400, 800]);
        assert_eq!(pauses[8..], [12_800, 25_600, 30_000, 30_000]);
    }
}
