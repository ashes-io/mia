//! The mia behind the window, as a test or a picture needs it.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    future,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{App, AppContext as _, Task, WeakEntity};
use mia_domain::*;
use mia_models::{CallError, Draft, Helper, Keys, Model, Provider, sendable_key};
use mia_terminal::Terminal;
use mia_ui::{Browser, Closeup, Earlier, Excerpt, Host, News, TellReview};

use super::{Cast, Scripted, added, ago, cast};

/// How many entries of a transcript are known at first, and how many come with each step back.
pub const PAGE: usize = 100;

/// How long it takes to go back.
pub const LOADING: Duration = Duration::from_millis(40);

/// What is said in a session, and what goes on there.
#[derive(Clone, Default)]
pub struct Talk {
    pub events: Vec<Event>,
    pub live: Live,
    /// The agent's own interface, in Terminal mode.
    pub terminal: Option<Arc<Terminal>>,
}

/// What a session has changed, or why nobody can say.
type Reviewed = Result<Review, Refused>;
type Tell = Rc<dyn Fn(Reviewed, &mut App)>;
type Compare = Rc<dyn Fn(&ChangedFile) -> Result<String, Refused>>;

/// Where an agent is, and the models it offers.
type Findings = (
    Result<Installation, Obstacle>,
    Result<Vec<ModelSpec>, Refused>,
);

/// Secrets and environment variables that the stand-in service holds for tests.
#[derive(Clone, Default)]
pub struct Secrets {
    pub broken: Option<String>,
    pub keys: HashMap<(ProviderId, String), String>,
    pub variables: HashMap<(AgentId, String), String>,
    pub environment: HashMap<String, String>,
    pub needed_variables: HashMap<AgentId, Vec<String>>,
}

impl Keys for Secrets {
    fn variable(&self, name: &str) -> Option<String> {
        self.environment.get(name).cloned()
    }

    fn stored(&self, provider: &Provider, address: &str) -> Result<Option<Secret>, KeyringError> {
        if let Some(reason) = &self.broken {
            return Err(KeyringError(reason.clone()));
        }
        let found = self.keys.get(&(provider.id, address.to_owned())).cloned();
        Ok(found.map(Secret::new))
    }
}

pub type UploadedFile = (Option<SessionId>, String, Vec<u8>);
type HeldCommand = async_channel::Receiver<Result<(), Refused>>;

/// Tells the window what goes on in the sessions, and notes what the user wants done.
#[derive(Clone)]
pub struct Backstage {
    pub sent: Rc<RefCell<Vec<Command>>>,
    pub secrets: Rc<RefCell<Secrets>>,
    pub starts_at_login: Rc<Cell<bool>>,
    /// The user has decided to end mia.
    pub has_quit: Rc<Cell<bool>>,
    /// Why nothing is done that the user wants, unless it is.
    pub refuses: Rc<RefCell<Option<Refused>>>,
    held: Rc<RefCell<Option<HeldCommand>>>,
    pub agents: Rc<RefCell<Vec<Cast>>>,
    reviews: Rc<RefCell<HashMap<SessionId, Reviewed>>>,
    /// Who follows a review now.
    followers: Rc<RefCell<HashMap<SessionId, Tell>>>,
    compare: Rc<RefCell<Compare>>,
    /// What discarding changes would destroy.
    pub loss: Rc<RefCell<Loss>>,
    /// What each helper writes.
    pub drafts: Rc<RefCell<BTreeMap<Helper, Draft>>>,
    /// What comes of any agent that the user has added.
    pub added: Rc<RefCell<Findings>>,
    /// The files of the bots, as seen from each of their spaces.
    pub files: Rc<RefCell<HashMap<Space, BTreeMap<BotFile, String>>>>,
    /// The startup instructions and Mia tools of each session.
    pub instructions: Rc<RefCell<HashMap<SessionId, SessionInstructions>>>,
    /// Kept workflow scripts, keyed by project (`None` for shared scripts across all projects).
    pub workflows: Rc<RefCell<HashMap<Option<ProjectId>, Vec<KeptWorkflow>>>>,
    /// What came of the automations, the newest first.
    pub runs: Rc<RefCell<HashMap<AutomationId, Vec<Run>>>>,
    /// What was kept, in the order in which it came.
    pub pictures: Rc<RefCell<Vec<(PictureId, Picture)>>>,
    pub uploaded_files: Rc<RefCell<Vec<UploadedFile>>>,
    pub remote: Rc<RefCell<RemoteStatus>>,
    pub remote_line: Rc<RefCell<Option<RemoteLine>>>,
    pub clock_offset: Rc<Cell<jiff::SignedDuration>>,
    pub waiting: Rc<Cell<usize>>,
    pub remote_folders: Rc<RefCell<HashMap<PathBuf, Vec<FolderEntry>>>>,
    pub expected_pairing_code: Rc<RefCell<Option<String>>>,
    pub browser: Scripted,
    /// Is there in place of the scripted one.
    pub real_browser: Option<Rc<dyn Browser>>,
    talks: Rc<RefCell<HashMap<SessionId, Talk>>>,
    watched: Rc<RefCell<HashMap<SessionId, WeakEntity<Closeup>>>>,
}

impl Default for Backstage {
    fn default() -> Self {
        Self {
            sent: Rc::default(),
            secrets: Rc::default(),
            starts_at_login: Rc::default(),
            has_quit: Rc::default(),
            refuses: Rc::default(),
            held: Rc::default(),
            agents: Rc::new(RefCell::new(cast())),
            reviews: Rc::default(),
            followers: Rc::default(),
            compare: Rc::new(RefCell::new(Rc::new(|_| Err(Hurdle::Changed.into())))),
            loss: Rc::default(),
            drafts: Rc::default(),
            added: Rc::new(RefCell::new((
                Ok(Installation {
                    program: "/usr/bin/mine".into(),
                    version: None,
                }),
                Ok(Vec::new()),
            ))),
            files: Rc::default(),
            instructions: Rc::default(),
            workflows: Rc::default(),
            runs: Rc::default(),
            pictures: Rc::default(),
            uploaded_files: Rc::default(),
            remote: Rc::new(RefCell::new(RemoteStatus {
                enabled: false,
                service_name: "studio.example".into(),
                tls: RemoteTls::Own,
                port: 7443,
                public_address: None,
                addresses: vec!["198.51.100.12:7443".into()],
                fingerprint: "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2"
                    .into(),
                pairing: None,
                devices: Vec::new(),
            })),
            remote_line: Rc::default(),
            clock_offset: Rc::default(),
            waiting: Rc::default(),
            remote_folders: Rc::default(),
            expected_pairing_code: Rc::default(),
            browser: Scripted::default(),
            real_browser: None,
            talks: Rc::default(),
            watched: Rc::default(),
        }
    }
}

impl Backstage {
    pub fn with(talks: impl IntoIterator<Item = (SessionId, Talk)>) -> Self {
        let backstage = Self::default();
        backstage.talks.borrow_mut().extend(talks);
        backstage
    }

    /// Has files compared this way.
    pub fn compares(&self, compare: impl Fn(&ChangedFile) -> Result<String, Refused> + 'static) {
        self.compare.replace(Rc::new(compare));
    }

    /// A session has changed this before anyone looks.
    pub fn has_changed(&self, session: SessionId, review: Reviewed) {
        self.reviews.borrow_mut().insert(session, review);
    }

    /// A session has changed this by now, and whoever looks hears of it.
    pub fn changes(&self, session: SessionId, review: Reviewed, cx: &mut App) {
        self.has_changed(session, review.clone());
        let follower = self.followers.borrow().get(&session).cloned();
        if let Some(tell) = follower {
            tell(review, cx);
        }
    }

    pub fn is_followed(&self, session: SessionId) -> bool {
        self.followers.borrow().contains_key(&session)
    }

    fn known(&self, agent: &AgentId) -> Findings {
        let secrets = self.secrets.borrow();
        if let Some(needed) = secrets.needed_variables.get(agent) {
            if let Some(reason) = &secrets.broken {
                return (Err(Obstacle::NoKeyring(reason.clone())), Ok(Vec::new()));
            }
            for name in needed {
                if !secrets
                    .variables
                    .contains_key(&(agent.clone(), name.clone()))
                {
                    return (Err(Obstacle::NoSecret(name.clone())), Ok(Vec::new()));
                }
            }
        }
        drop(secrets);
        let agents = self.agents.borrow();
        let known = agents.iter().find(|it| it.profile.id == *agent);
        match known {
            Some(it) => (it.found.clone(), it.models.clone()),
            None => self.added.borrow().clone(),
        }
    }

    /// Something goes on in a session.
    pub fn tell(&self, session: SessionId, events: Vec<Event>, live: Live, cx: &mut App) {
        let mut talks = self.talks.borrow_mut();
        let talk = talks.entry(session).or_default();
        talk.events.extend(events.iter().cloned());
        talk.live = live;
        drop(talks);
        self.bring_news(session, events, cx);
    }

    /// Another program shows the agent's own interface.
    pub fn show_terminal(&self, session: SessionId, terminal: Option<Arc<Terminal>>, cx: &mut App) {
        let mut talks = self.talks.borrow_mut();
        talks.entry(session).or_default().terminal = terminal;
        drop(talks);
        self.bring_news(session, Vec::new(), cx);
    }

    fn bring_news(&self, session: SessionId, events: Vec<Event>, cx: &mut App) {
        let Some(closeup) = self.watched.borrow().get(&session).cloned() else {
            return;
        };
        let talks = self.talks.borrow();
        let news = News {
            excerpt: Excerpt {
                events,
                earlier: None,
            },
            live: talks[&session].live.clone(),
            terminal: talks[&session].terminal.clone(),
        };
        drop(talks);
        closeup
            .update(cx, |closeup, cx| closeup.hear(news, cx))
            .ok();
    }
    /// Holds the next command in flight until the test answers through the returned sender.
    pub fn hold_next(&self) -> async_channel::Sender<Result<(), Refused>> {
        let (tx, rx) = async_channel::bounded(1);
        self.held.borrow_mut().replace(rx);
        tx
    }
}

impl Host for Backstage {
    fn send(&self, command: Command, cx: &mut App) -> Task<Result<(), Refused>> {
        self.sent.borrow_mut().push(command.clone());
        if let Some(rx) = self.held.borrow_mut().take() {
            return cx.background_spawn(async move { rx.recv().await.unwrap_or(Ok(())) });
        }
        if let Some(refused) = self.refuses.borrow().clone() {
            return Task::ready(Err(refused));
        }
        let BotCommand::Write {
            space,
            file,
            seen,
            text,
        } = (match command {
            Command::KeepPicture { id, picture } => {
                self.pictures.borrow_mut().push((id, picture));
                return Task::ready(Ok(()));
            }
            Command::Bot(command) => command,
            _ => return Task::ready(Ok(())),
        })
        else {
            return Task::ready(Ok(()));
        };
        let mut files = self.files.borrow_mut();
        let files = files.entry(space).or_default();
        if files.get(&file) != seen.as_ref() {
            return Task::ready(Err(Refused::Changed));
        }
        files.insert(file, text);
        Task::ready(Ok(()))
    }

    fn quit(&self, _: &mut App) {
        self.has_quit.set(true);
    }

    fn follow_review(&self, session: SessionId, tell: TellReview, cx: &mut App) -> Task<()> {
        let tell: Tell = tell.into();
        self.followers.borrow_mut().insert(session, tell.clone());
        let followed = Followed(session, self.followers.clone());
        let review = self.reviews.borrow().get(&session).cloned();
        cx.spawn(async move |cx| {
            let _followed = followed;
            if let Some(review) = review {
                cx.update(|cx| tell(review, cx));
            }
            future::pending().await
        })
    }

    fn compare(
        &self,
        _: SessionId,
        file: &ChangedFile,
        _: &mut App,
    ) -> Task<Result<String, Refused>> {
        let compare = self.compare.borrow().clone();
        Task::ready(compare(file))
    }

    fn loss(&self, _: SessionId, _: &mut App) -> Task<Result<Loss, Refused>> {
        Task::ready(Ok(self.loss.borrow().clone()))
    }

    fn draft_about_changes(
        &self,
        _: SessionId,
        helper: Helper,
        _: &mut App,
    ) -> Task<Result<Draft, Refused>> {
        let draft = self.drafts.borrow().get(&helper).cloned();
        Task::ready(draft.ok_or(Refused::Empty))
    }

    fn folder(&self) -> &Path {
        Path::new("/home/you/.local/share/mia")
    }

    fn is_here(&self) -> bool {
        self.remote_line.borrow().is_none()
    }

    fn clock_offset(&self) -> jiff::SignedDuration {
        self.clock_offset.get()
    }

    fn remote_line(&self) -> Option<RemoteLine> {
        self.remote_line.borrow().clone()
    }

    fn waiting_to_send(&self) -> usize {
        self.waiting.get()
    }

    fn remote_status(&self, _: &mut App) -> Task<Result<RemoteStatus, Refused>> {
        Task::ready(Ok(self.remote.borrow().clone()))
    }

    fn change_remote(
        &self,
        change: RemoteChange,
        _: &mut App,
    ) -> Task<Result<RemoteStatus, Refused>> {
        let mut status = self.remote.borrow_mut();
        match change {
            RemoteChange::SetEnabled(enabled) => {
                status.enabled = enabled;
                if !enabled {
                    status.pairing = None;
                }
            }
            RemoteChange::SetTls(tls) => {
                status.tls = tls;
                status.pairing = None;
                status.addresses = match tls {
                    RemoteTls::Own => vec![format!("198.51.100.12:{}", status.port)],
                    RemoteTls::Proxy => vec![format!("127.0.0.1:{}", status.port)],
                };
            }
            RemoteChange::SetPort(port) => {
                status.port = port;
                status.addresses = match status.tls {
                    RemoteTls::Own => vec![format!("198.51.100.12:{port}")],
                    RemoteTls::Proxy => vec![format!("127.0.0.1:{port}")],
                };
            }
            RemoteChange::SetPublicAddress(addr) => {
                status.public_address = addr;
            }
            RemoteChange::SetServiceName(name) => {
                status.service_name = name;
            }
            RemoteChange::PairDevice { .. } => {
                status.pairing = Some(PairingOffer {
                    code: "mia1-test-one-time-code".into(),
                    expires_at: jiff::Timestamp::now() + jiff::SignedDuration::from_mins(10),
                });
            }
            RemoteChange::CancelPairing => {
                status.pairing = None;
            }
            RemoteChange::TurnAway(id) => {
                status.devices.retain(|d| d.id != id);
            }
        }
        Task::ready(Ok(status.clone()))
    }

    fn connect_device(
        &self,
        _device_name: &str,
        code: &str,
        _: &mut App,
    ) -> Task<Result<RemoteLine, String>> {
        let expected = self.expected_pairing_code.borrow().clone();
        if expected.as_deref() == Some(code) {
            let line = RemoteLine {
                device_id: uuid::Uuid::from_u128(99).into(),
                service_name: "studio.example".into(),
                address: "198.51.100.12:7443".into(),
            };
            *self.remote_line.borrow_mut() = Some(line.clone());
            Task::ready(Ok(line))
        } else {
            Task::ready(Err(
                "the pairing code was rejected, expired, or used already".into(),
            ))
        }
    }

    fn disconnect_device(&self, _: &mut App) -> Task<Result<(), Refused>> {
        *self.remote_line.borrow_mut() = None;
        Task::ready(Ok(()))
    }

    fn list_folder(
        &self,
        path: Option<PathBuf>,
        _: &mut App,
    ) -> Task<Result<FolderListing, Refused>> {
        let folders = self.remote_folders.borrow();
        if !folders.is_empty() {
            let target = path.unwrap_or_else(|| PathBuf::from("/srv/projects"));
            let target = if target == Path::new("~") {
                PathBuf::from("/srv/projects")
            } else {
                target
            };
            let Some(entries) = folders.get(&target) else {
                return Task::ready(Err(Refused::NotAFolder));
            };
            let parent = target.parent().filter(|p| *p != target).map(Path::to_owned);
            return Task::ready(Ok(FolderListing {
                path: target,
                parent,
                entries: entries.clone(),
            }));
        }
        let given = match path {
            Some(p) => match p.to_str().and_then(|s| s.strip_prefix('~')) {
                Some(rest) => std::env::home_dir()
                    .unwrap_or_else(|| PathBuf::from("/"))
                    .join(rest.trim_start_matches('/')),
                None => p,
            },
            None => std::env::home_dir().unwrap_or_else(|| PathBuf::from("/")),
        };
        if !given.is_absolute() || !given.is_dir() {
            return Task::ready(Err(Refused::NotAFolder));
        }
        Task::ready(Ok(FolderListing {
            parent: given.parent().filter(|p| *p != given).map(Path::to_owned),
            path: given,
            entries: Vec::new(),
        }))
    }

    fn keep_file(
        &self,
        session: Option<SessionId>,
        name: String,
        content: Vec<u8>,
        cx: &mut App,
    ) -> Task<Result<PathBuf, Refused>> {
        self.uploaded_files
            .borrow_mut()
            .push((session, name.clone(), content));
        let path = PathBuf::from(format!("/srv/uploads/{name}"));
        if let Some(rx) = self.held.borrow_mut().take() {
            return cx.background_spawn(async move {
                rx.recv().await.unwrap_or(Ok(()))?;
                Ok(path)
            });
        }
        if let Some(refused) = self.refuses.borrow().clone() {
            return Task::ready(Err(refused));
        }
        Task::ready(Ok(path))
    }

    fn starts_at_login(&self) -> Option<bool> {
        self.is_here().then(|| self.starts_at_login.get())
    }

    fn start_at_login(&self, starts: bool) -> Result<(), Refused> {
        self.starts_at_login.set(starts);
        self.refuses.borrow().clone().map_or(Ok(()), Err)
    }

    fn keep_picture(
        &self,
        _: SessionId,
        id: PictureId,
        picture: Picture,
        _: &mut App,
    ) -> Task<Result<PathBuf, Refused>> {
        let mut pictures = self.pictures.borrow_mut();
        pictures.push((id, picture));
        Task::ready(Ok(format!("/pictures/{}.png", pictures.len()).into()))
    }

    /// All of the user's own that were not kept here show the same.
    fn picture(
        &self,
        session: Option<SessionId>,
        id: PictureId,
        _: &mut App,
    ) -> Task<Result<Picture, Refused>> {
        let pictures = self.pictures.borrow();
        let found = pictures.iter().find(|(known, _)| *known == id);
        let picture = match (found, session) {
            (Some((_, picture)), _) => Some(picture.clone()),
            (None, None) => Picture::new(include_bytes!("picture.png").to_vec()),
            (None, Some(_)) => None,
        };
        Task::ready(picture.ok_or(Refused::PictureGone))
    }

    fn agents(&self, settings: &AgentSettings) -> Vec<Profile> {
        let agents = self.agents.borrow();
        let known = agents.iter().map(|it| it.profile.clone());
        known.chain(settings.custom.iter().map(added)).collect()
    }

    fn find(&self, agent: &AgentId, _: &mut App) -> Task<Result<Installation, Obstacle>> {
        Task::ready(self.known(agent).0)
    }

    fn models(&self, agent: &AgentId, _: &mut App) -> Task<Result<Vec<ModelSpec>, Refused>> {
        Task::ready(self.known(agent).1)
    }

    fn store_variable(
        &self,
        agent: &AgentId,
        name: &str,
        secret: Secret,
        _: &mut App,
    ) -> Task<Result<(), Refused>> {
        let mut secrets = self.secrets.borrow_mut();
        if let Some(reason) = &secrets.broken {
            return Task::ready(Err(Refused::Keyring(KeyringError(reason.clone()))));
        }
        secrets
            .variables
            .insert((agent.clone(), name.to_owned()), secret.expose().to_owned());
        Task::ready(Ok(()))
    }

    fn delete_variable(
        &self,
        agent: &AgentId,
        name: &str,
        _: &mut App,
    ) -> Task<Result<(), Refused>> {
        let mut secrets = self.secrets.borrow_mut();
        if let Some(reason) = &secrets.broken {
            return Task::ready(Err(Refused::Keyring(KeyringError(reason.clone()))));
        }
        secrets.variables.remove(&(agent.clone(), name.to_owned()));
        Task::ready(Ok(()))
    }

    fn store_key(
        &self,
        provider: &Provider,
        key: Secret,
        _: &mut App,
    ) -> Task<Result<(), CallError>> {
        let prepared =
            sendable_key(&key).and_then(|key| Ok((key, provider.key_address()?.to_owned())));
        let (key, address) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Task::ready(Err(error)),
        };
        let mut secrets = self.secrets.borrow_mut();
        if let Some(reason) = &secrets.broken {
            return Task::ready(Err(CallError::Keyring(reason.clone())));
        }
        secrets.keys.retain(|(id, _), _| *id != provider.id);
        secrets
            .keys
            .insert((provider.id, address), key.expose().to_owned());
        Task::ready(Ok(()))
    }

    fn delete_key(&self, provider: &Provider, _: &mut App) -> Task<Result<(), CallError>> {
        let mut secrets = self.secrets.borrow_mut();
        if let Some(reason) = &secrets.broken {
            return Task::ready(Err(CallError::Keyring(reason.clone())));
        }
        secrets.keys.retain(|(id, _), _| *id != provider.id);
        Task::ready(Ok(()))
    }

    fn check_key(&self, provider: &Provider, _: &mut App) -> Task<Result<(), CallError>> {
        let secrets = self.secrets.borrow().clone();
        Task::ready(provider.check_key(&secrets))
    }

    fn list_models(
        &self,
        provider: &Provider,
        cancel: Cancel,
        cx: &mut App,
    ) -> Task<Result<Vec<Model>, CallError>> {
        let provider = provider.clone();
        let secrets = self.secrets.borrow().clone();
        cx.background_spawn(async move {
            let (done, result) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = done.send_blocking(provider.list_models(&secrets, &cancel));
            });
            result.recv().await.unwrap_or(Err(CallError::Cancelled))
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
        let (provider, model, options) = (provider.clone(), model.clone(), options.clone());
        let secrets = self.secrets.borrow().clone();
        cx.background_spawn(async move {
            let (done, result) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = done.send_blocking(provider.test(&model, &options, &secrets, &cancel));
            });
            result.recv().await.unwrap_or(Err(CallError::Cancelled))
        })
    }

    fn runs(
        &self,
        automation: AutomationId,
        limit: u32,
        _: &mut App,
    ) -> Task<Result<Vec<Run>, Refused>> {
        let runs = self.runs.borrow();
        let runs = runs.get(&automation).cloned().unwrap_or_default();
        Task::ready(Ok(runs.into_iter().take(limit as usize).collect()))
    }

    fn files(
        &self,
        space: Space,
        _: &mut App,
    ) -> Task<Result<BTreeMap<BotFile, Written>, Refused>> {
        let files = self.files.borrow().get(&space).cloned();
        let written = |(file, text)| {
            let changed_at = Some(ago(125));
            (file, Written { text, changed_at })
        };
        let files = files.unwrap_or_default().into_iter().map(written);
        Task::ready(Ok(files.collect()))
    }

    fn instructions(
        &self,
        session: SessionId,
        _: &mut App,
    ) -> Task<Result<SessionInstructions, Refused>> {
        if let Some(refused) = self.refuses.borrow().clone() {
            return Task::ready(Err(refused));
        }
        let found = self
            .instructions
            .borrow()
            .get(&session)
            .cloned()
            .unwrap_or_default();
        Task::ready(Ok(found))
    }

    fn workflows(&self, space: Space, _: &mut App) -> Task<Result<Vec<KeptWorkflow>, Refused>> {
        if let Some(refused) = self.refuses.borrow().clone() {
            return Task::ready(Err(refused));
        }
        let all = self.workflows.borrow();
        let mut out: Vec<KeptWorkflow> = space
            .project
            .and_then(|project| all.get(&Some(project)))
            .cloned()
            .unwrap_or_default();
        for shared in all.get(&None).into_iter().flatten() {
            if out.iter().all(|known| known.name != shared.name) {
                out.push(shared.clone());
            }
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Task::ready(Ok(out))
    }

    fn keep_workflow(
        &self,
        space: Space,
        name: String,
        script: String,
        _: &mut App,
    ) -> Task<Result<(), Refused>> {
        if let Some(refused) = self.refuses.borrow().clone() {
            return Task::ready(Err(refused));
        }
        let trimmed = name.trim();
        let stem = trimmed.strip_suffix(".star").unwrap_or(trimmed);
        if stem.is_empty()
            || stem.starts_with('.')
            || stem.contains(['/', '\\', '\0'])
            || stem.contains("..")
        {
            return Task::ready(Err(Refused::NotWritten(format!(
                "`{trimmed}` is not a valid workflow name"
            ))));
        }
        let description = script
            .lines()
            .next()
            .and_then(|line| line.strip_prefix('#'))
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let entry = KeptWorkflow {
            name: stem.to_owned(),
            description,
            script,
            is_project: space.project.is_some(),
        };
        let mut workflows = self.workflows.borrow_mut();
        let bucket = workflows.entry(space.project).or_default();
        bucket.retain(|known| known.name != entry.name);
        bucket.push(entry);
        Task::ready(Ok(()))
    }

    fn watch(&self, session: SessionId, closeup: WeakEntity<Closeup>, cx: &mut App) -> Task<()> {
        let talk = self.talks.borrow().get(&session).cloned();
        self.watched.borrow_mut().insert(session, closeup.clone());
        let Talk {
            events,
            live,
            terminal,
        } = talk.unwrap_or_default();
        let count = events.len();
        let news = News {
            excerpt: page(events.into(), count, self.refuses.clone()),
            live,
            terminal,
        };
        cx.spawn(async move |cx| {
            closeup
                .update(cx, |closeup, cx| closeup.hear(news, cx))
                .ok();
        })
    }

    fn browser(&self) -> Rc<dyn Browser> {
        match &self.real_browser {
            Some(browser) => browser.clone(),
            None => Rc::new(self.browser.clone()),
        }
    }
}

/// Until it is dropped, somebody follows the review of a session.
struct Followed(SessionId, Rc<RefCell<HashMap<SessionId, Tell>>>);

impl Drop for Followed {
    fn drop(&mut self) {
        self.1.borrow_mut().remove(&self.0);
    }
}

fn page(events: Rc<[Event]>, end: usize, refuses: Rc<RefCell<Option<Refused>>>) -> Excerpt {
    let start = end.saturating_sub(PAGE);
    let shown = events[start..end].to_vec();
    let earlier = (start > 0).then(|| -> Earlier {
        Box::new(move |cx| {
            let (events, refuses) = (events.clone(), refuses.clone());
            cx.spawn(async move |cx| {
                cx.background_executor().timer(LOADING).await;
                match refuses.borrow().clone() {
                    Some(refused) => Err(refused),
                    None => Ok(page(events, start, refuses.clone())),
                }
            })
        })
    });
    Excerpt {
        events: shown,
        earlier,
    }
}
