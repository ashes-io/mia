use std::{
    collections::BTreeMap,
    io, mem,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use jiff::{SignedDuration, Timestamp};
use mia_browser::{
    DownloadError, Event::Died, Fetched, NoBrowser, PageId, Program, Refusal, Screen, Size,
};
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, Cancel, ChangedFile, Command, Event,
    FolderListing, Installation, KeptWorkflow, Loss, ModelSpec, OptionValue, Picture, PictureId,
    Profile, Refused, Review, Run, Secret, SessionId, SessionInstructions, Space, Trouble,
    Workbench, Written,
};
use mia_engine::{Answer, Feed, Follower, News, Page, Position};
use mia_models::{CallError, Draft, Helper, Model, Provider};
use mia_terminal::{Mirror, Terminal};
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    Build, Called, Caller, PageView, Reply, call,
    frames::{Frame, Frames, MEETING, Number, Voice},
    hearing::{Again, Hearing, Once},
    meeting::Purpose,
    questions::{
        Ask, Browsed, GiveSecret, Pages, Question, Remark, SecretFrame, Seen, SessionNews,
        TerminalNews,
    },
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
    /// A service of another build has taken over, and this window cannot speak to it.
    Replaced(Build),
    /// It has said goodbye. Nothing comes any more.
    Ended,
}

/// What has happened in the browser, in this order, and which pages there are now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Browsing {
    /// All but what a [view](Service::view) tells, and that pages are others than before. What
    /// happens while the service is away is lost, except that the browser has died with it.
    pub events: Vec<mia_browser::Event>,
    /// Those of all sessions that have any, each oldest first.
    pub pages: BTreeMap<SessionId, Vec<mia_browser::Page>>,
}

/// What this end knows of the other.
pub(crate) struct Line {
    is_remote: bool,
    may_share: bool,
    dial_page: DialPage,
    talk: Mutex<Talk>,
    presence: Mutex<(Presence, Vec<Feed<Presence>>)>,
    waiting: Mutex<(usize, Vec<Feed<usize>>)>,
    clock_offset: Mutex<SignedDuration>,
    /// Rings when `wish` has changed.
    bell: Condvar,
}

pub(crate) enum DialError {
    Transient,
    Fatal(String),
}

type DialPage = Box<dyn Fn() -> io::Result<Caller> + Send + Sync>;
type Reconnect = Box<dyn Fn(&Line) -> Result<Called, DialError> + Send>;

struct Talk {
    /// `None` while nobody is there.
    voice: Option<Arc<Voice>>,
    asked: BTreeMap<Number, Asked>,
    last: Number,
    wish: Wish,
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
        Self::start(caller, false, may_share, dial_page, reconnect, hear)
    }

    pub(crate) fn open_remote(
        caller: Caller,
        dial_page: DialPage,
        reconnect: Reconnect,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Self> {
        Self::start(caller, true, false, dial_page, reconnect, hear)
    }

    pub(crate) fn open_remote_waiting(
        initial_failure: Option<String>,
        dial_page: DialPage,
        reconnect: Reconnect,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Self> {
        let initial_presence = match &initial_failure {
            Some(reason) => Presence::Failed(reason.clone()),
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
                wish: Wish::None,
                is_over: false,
            }),
            presence: Mutex::new((initial_presence, Vec::new())),
            waiting: Mutex::new((0, Vec::new())),
            clock_offset: Mutex::new(SignedDuration::ZERO),
            bell: Condvar::new(),
        });
        let listener = Listener {
            line: line.clone(),
            reconnect,
            hear: Box::new(hear),
        };
        let thread = thread::Builder::new().name("service".into());
        thread.spawn(move || listener.listen_from_away(initial_failure))?;
        Ok(Self(line))
    }

    fn start(
        caller: Caller,
        is_remote: bool,
        may_share: bool,
        dial_page: DialPage,
        reconnect: Reconnect,
        hear: impl Fn(Value, Reply) + Send + 'static,
    ) -> io::Result<Self> {
        let (voice, frames) = caller.begin(&Purpose::Window)?;
        let line = Arc::new(Line {
            is_remote,
            may_share,
            dial_page,
            talk: Mutex::new(Talk {
                voice: Some(voice),
                asked: BTreeMap::new(),
                last: 0,
                wish: Wish::None,
                is_over: false,
            }),
            presence: Mutex::new((Presence::Here, Vec::new())),
            waiting: Mutex::new((0, Vec::new())),
            clock_offset: Mutex::new(SignedDuration::ZERO),
            bell: Condvar::new(),
        });
        let listener = Listener {
            line: line.clone(),
            reconnect,
            hear: Box::new(hear),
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

    /// Looks for the service once more after that has [failed](Presence::Failed).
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

    /// Reads the bytes of a file that a page of `session` has downloaded on the service.
    pub fn read_download(&self, session: SessionId, path: &Path) -> Answer<Vec<u8>> {
        self.look(Ask::ReadDownload {
            session,
            path: path.to_owned(),
        })
    }

    /// Every agent there is with these settings, whether it is installed or not. Both ends have
    /// the same ones, so nobody has to be asked.
    pub fn agents(&self, settings: &AgentSettings) -> Vec<Profile> {
        let custom = settings.custom.iter().cloned().map(mia_agents::custom);
        let agents = mia_agents::agents().into_iter().chain(custom);
        agents.map(|agent| agent.profile()).collect()
    }

    /// Follows the browser.
    pub fn browsing(&self) -> Follower<Browsing> {
        let mut pages = Pages::new();
        self.0.follow(Ask::Browsing, move |said, feed| {
            let (event, now) = match serde_json::from_slice(said) {
                Ok(Browsed::Changed(event, now)) => (event, now),
                // It may be another service, and then the browser went with the last one.
                Ok(Browsed::Anew(now)) => ((!pages.is_empty()).then_some(Died), Some(now)),
                Err(_) => return false,
            };
            pages = now.unwrap_or_else(|| mem::take(&mut pages));
            feed.tell(|news: &mut Option<Browsing>| {
                let news = news.get_or_insert_default();
                news.events.extend(event);
                news.pages.clone_from(&pages);
            })
        })
    }

    /// Opens what the user typed as an address, or an empty page.
    pub fn open_page(
        &self,
        session: SessionId,
        address: Option<String>,
    ) -> Answer<Result<PageId, Refusal>> {
        self.0
            .ask(Ask::OpenPage { session, address }, Refused::Unknown)
    }

    pub fn close_page(&self, page: PageId) -> Answer<()> {
        self.0.ask(Ask::ClosePage(page), Refused::Unknown)
    }

    /// Lets the agent act on a page again.
    pub fn hand_back_page(&self, page: PageId) -> Answer<()> {
        self.0.ask(Ask::HandBack(page), Refused::Unknown)
    }

    /// Puts a page in front of the user. Its screens end when either end is gone, and at once if
    /// there is no such page.
    pub fn view(&self, page: PageId, size: Size) -> (PageView, Follower<Screen>) {
        let line = self.0.clone();
        let may_share = line.may_share;
        PageView::open(page, size, may_share, move || (line.dial_page)())
    }

    /// The browser that would be used now.
    pub fn browser_program(&self) -> Answer<Result<Program, NoBrowser>> {
        self.look(Ask::BrowserProgram)
    }

    /// The version of a browser that is newer than the downloaded copy, if there is one.
    pub fn newer_browser(&self) -> Answer<Result<Option<String>, DownloadError>> {
        self.look(Ask::NewerBrowser)
    }

    /// Downloads a browser, and tells how far that is. All windows share one download. It ends
    /// when the last one that follows it stops doing so, but goes on when a window closes.
    pub fn download_browser(&self) -> Follower<Result<Fetched, Refused>> {
        self.0.follow(Ask::DownloadBrowser, last)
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

    /// Puts the key of a provider into the service's keyring.
    pub fn store_key(&self, provider: Provider, key: Secret) -> Answer<Result<(), CallError>> {
        self.0.give_secret(GiveSecret::ProviderKey(provider), key)
    }

    /// Removes whatever key was stored for a provider from the service's keyring.
    pub fn delete_key(&self, provider: Provider) -> Answer<Result<(), CallError>> {
        self.0.ask(Ask::DeleteKey(provider), Refused::Unknown)
    }

    /// Whether there is a key where the provider's settings say, or none is needed.
    pub fn check_key(&self, provider: Provider) -> Answer<Result<(), CallError>> {
        self.look(Ask::CheckKey(provider))
    }

    /// Asks a provider for the models it offers.
    pub fn list_models(
        &self,
        provider: Provider,
        cancel: Cancel,
    ) -> Answer<Result<Vec<Model>, CallError>> {
        self.0.call_provider(Ask::ListModels(provider), cancel)
    }

    /// Tries a model of a provider with one short call, and says how long the answer took.
    pub fn test_model(
        &self,
        provider: Provider,
        model: Model,
        options: BTreeMap<String, OptionValue>,
        cancel: Cancel,
    ) -> Answer<Result<Duration, CallError>> {
        let ask = Ask::TestModel {
            provider,
            model,
            options,
        };
        self.0.call_provider(ask, cancel)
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
        self.0.wish(Wish::Close);
        if let Some(voice) = &lock(&self.0.talk).voice {
            voice.hang_up();
        }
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

    /// Asks the service to call a provider, and tells it to stop if `cancel` is triggered.
    fn call_provider<T: DeserializeOwned + Send + 'static>(
        self: &Arc<Self>,
        ask: Ask,
        cancel: Cancel,
    ) -> Answer<Result<T, CallError>> {
        if cancel.is_canceled() {
            return Ok(Err(CallError::Cancelled)).into();
        }
        let (sender, answer) = Answer::later();
        let cancelled = sender.clone();
        let mut hearing: Box<dyn Hearing> = Box::new(Once {
            sender,
            lost: Refused::OutOfReach,
        });
        let mut talk = lock(&self.talk);
        talk.last += 1;
        let number = talk.last;
        let question = Question::from(ask);
        match talk.send(number, &question) {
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
                drop(talk);
                let line = Arc::downgrade(self);
                cancel.on_cancel(move || {
                    if let Some(line) = line.upgrade() {
                        let mut talk = lock(&line.talk);
                        if talk.asked.remove(&number).is_some() {
                            let _ = talk.send(number, &Question::Enough);
                        }
                    }
                    let _ = cancelled.try_send(Ok(Err(CallError::Cancelled)));
                });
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
        lock(&self.talk).wish = wish;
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
        lock(&self.talk).wish == Wish::Close
    }

    /// Waits for a wish, and forgets it unless it is to close.
    fn is_to_try_again(&self) -> bool {
        let talk = lock(&self.talk);
        let nothing = |talk: &mut Talk| talk.wish == Wish::None;
        let talk = self.bell.wait_while(talk, nothing);
        let mut talk = talk.unwrap_or_else(PoisonError::into_inner);
        let is_to = talk.wish == Wish::TryAgain;
        if is_to {
            talk.wish = Wish::None;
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

    /// The service is back, and is asked again what is still of interest.
    fn resume(&self, voice: Arc<Voice>) {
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
    reconnect: Reconnect,
    hear: Hear,
}

/// How long to wait before looking for a service again that has just been started.
const PAUSE: Duration = Duration::from_millis(20);
/// How long to wait before dialing a remote computer again while the network is down.
const REDIAL: Duration = Duration::from_millis(120);

impl Listener {
    fn listen_from_away(self, initial_failure: Option<String>) {
        if let Some(reason) = initial_failure
            && self.fail(reason).is_none()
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
            if was_meant {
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
            if self.line.is_to_close() {
                return None;
            }
            match (self.reconnect)(&self.line) {
                Ok(Called::Service(caller)) => {
                    if let Ok((voice, frames)) = caller.begin(&Purpose::Window) {
                        self.line.resume(voice);
                        return Some(frames);
                    }
                    if self.line.is_remote && !self.line.is_to_close() {
                        thread::sleep(REDIAL);
                    }
                }
                Ok(Called::Other(build)) => {
                    self.line.is(Presence::Replaced(build));
                    return None;
                }
                Ok(Called::Nobody) => {
                    if self.line.is_remote {
                        thread::sleep(REDIAL);
                    } else {
                        self.fail("it does not answer".into())?;
                    }
                }
                Err(DialError::Transient) => {
                    if !self.line.is_to_close() {
                        thread::sleep(REDIAL);
                    }
                }
                Err(DialError::Fatal(reason)) => {
                    self.line.fail_waiting();
                    self.fail(reason)?;
                }
            }
        }
    }

    /// Says what has gone wrong, and waits until the user wants another try.
    fn fail(&self, reason: String) -> Option<()> {
        self.line.is(Presence::Failed(reason));
        self.line.is_to_try_again().then_some(())?;
        self.line.is(Presence::Gone);
        Some(())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
