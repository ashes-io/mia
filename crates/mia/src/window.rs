//! What is behind the window: the engine works, the window shows what it knows and tells it what
//! the user wants.

use std::{cell::RefCell, collections::BTreeMap, path::Path, rc::Rc, sync::Arc};

use gpui_kit::{App, AppContext as _, AsyncApp, Entity, Task, WeakEntity};
use jiff::Timestamp;
use mia_browser::Browser;
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, ChangedFile, Command, DataError, Event,
    Installation, Loss, ModelSpec, Obstacle, PictureId, Profile, Refused, Run, SessionId, Space,
    Trouble, Workbench, Written,
};
use mia_engine::{Answer, Engine, Follower, Position, StartError, World};
use mia_models::{Draft, Helper};
use mia_ui::{
    ActiveLanguage as _, Closeup, Earlier, Excerpt, Host, MainWindow, News, Notices, TellReview,
};

use crate::{Places, tray::Tray};

/// How many entries of a transcript are fetched with each step back.
const PAGE: u32 = 100;

/// Everything there is while mia runs. All of it belongs to the thread that draws.
pub struct Mia {
    places: Places,
    /// Whether other programs can look into this one.
    is_debugged: bool,
    /// `None` while the data cannot be used.
    pub engine: RefCell<Option<Engine>>,
    /// What the engine last knew.
    pub known: RefCell<Arc<Workbench>>,
    pub window: RefCell<Option<WeakEntity<MainWindow>>>,
    /// Stands for the window while that is closed.
    pub tray: RefCell<Option<Tray>>,
    /// Calls the user while they do not look. `None` as long as nothing is known.
    pub notices: RefCell<Option<Entity<Notices>>>,
}

/// The mia that the window sees.
pub struct Behind(pub Rc<Mia>);

impl Host for Behind {
    fn send(&self, command: Command, cx: &mut App) -> Task<Result<(), Refused>> {
        self.0.send(command, cx)
    }

    fn watch(&self, session: SessionId, closeup: WeakEntity<Closeup>, cx: &mut App) -> Task<()> {
        let mia = self.0.clone();
        let engine = mia.engine.borrow();
        let Some(mut news) = engine.as_ref().map(|engine| engine.session(session)) else {
            return Task::ready(());
        };
        drop(engine);
        cx.spawn(async move |cx| {
            while let Some(it) = news.next().await {
                let news = News {
                    excerpt: mia.excerpt(session, it.events, it.earlier),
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
        let engine = self.0.engine.borrow();
        let Some(mut reviews) = engine.as_ref().map(|engine| engine.review(session)) else {
            return Task::ready(());
        };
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
        let lines = self.0.ask(|engine| engine.compare(session, file.clone()));
        cx.spawn(async move |_| answer(lines).await)
    }

    fn loss(&self, session: SessionId, cx: &mut App) -> Task<Result<Loss, Refused>> {
        let loss = self.0.ask(|engine| engine.loss(session));
        cx.spawn(async move |_| answer(loss).await)
    }

    fn draft_about_changes(
        &self,
        session: SessionId,
        helper: Helper,
        cx: &mut App,
    ) -> Task<Result<Draft, Refused>> {
        let language = cx.language().pick("English", "简体中文").to_owned();
        let draft = |engine: &Engine| engine.draft_about_changes(session, helper, language);
        let draft = self.0.ask(draft);
        cx.spawn(async move |_| answer(draft).await)
    }

    fn folder(&self) -> &Path {
        &self.0.places.data
    }

    fn picture(&self, id: PictureId) -> Arc<Path> {
        mia_store::picture_file(&self.0.places.data, id).into()
    }

    fn is_debugged(&self) -> bool {
        self.0.is_debugged
    }

    fn agents(&self, settings: &AgentSettings) -> Vec<Profile> {
        let engine = self.0.engine.borrow();
        engine
            .as_ref()
            .map(|engine| engine.agents(settings))
            .unwrap_or_default()
    }

    fn find(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Installation, Obstacle>> {
        let found = self.0.ask(|engine| engine.find(agent.clone()));
        cx.spawn(async move |_| {
            answer(found).await.map_err(|refused| match refused {
                Refused::Agent(obstacle) => obstacle,
                refused => Obstacle::Failed(refused.to_string()),
            })
        })
    }

    fn models(&self, agent: &AgentId, cx: &mut App) -> Task<Result<Vec<ModelSpec>, Refused>> {
        let models = self.0.ask(|engine| engine.models(agent.clone()));
        cx.spawn(async move |_| answer(models).await)
    }

    fn runs(
        &self,
        automation: AutomationId,
        limit: u32,
        cx: &mut App,
    ) -> Task<Result<Vec<Run>, Refused>> {
        let runs = self.0.ask(|engine| engine.runs(automation, limit));
        cx.spawn(async move |_| answer(runs).await)
    }

    fn files(
        &self,
        space: Space,
        cx: &mut App,
    ) -> Task<Result<BTreeMap<BotFile, Written>, Refused>> {
        let folder = self.0.ask(|engine| engine.space_folder(space));
        cx.background_spawn(async move {
            let files = answer(folder).await?.files();
            files.map_err(|error| Refused::Unreadable(error.to_string()))
        })
    }

    fn browser(&self) -> Rc<dyn mia_ui::Browser> {
        let engine = self.0.engine.borrow();
        let engine = engine
            .as_ref()
            .expect("only what the engine knows is shown");
        Rc::new(engine.browser().clone())
    }
}

/// The answer to a question, or that there is nobody to answer it.
async fn answer<T>(answer: Option<Answer<T>>) -> Result<T, Refused> {
    answer.ok_or(Refused::Quitting)?.get().await
}

impl Mia {
    pub fn new(places: Places, is_debugged: bool) -> Self {
        Self {
            places,
            is_debugged,
            engine: RefCell::default(),
            known: RefCell::default(),
            window: RefCell::default(),
            tray: RefCell::default(),
            notices: RefCell::default(),
        }
    }

    /// What a window has to show. The engine is started if it does not run yet.
    pub async fn state(self: &Rc<Self>, cx: &mut AsyncApp) -> Result<Arc<Workbench>, Trouble> {
        let news = self.engine.borrow().as_ref().map(Engine::workbench);
        match news {
            Some(mut news) => Ok(news.next().await.unwrap_or_default()),
            None => cx.update(|cx| self.start(cx)),
        }
    }

    /// Starts the engine and says what it knows.
    fn start(self: &Rc<Self>, cx: &mut App) -> Result<Arc<Workbench>, Trouble> {
        let engine = Engine::start(world(&self.places)).map_err(cause);
        let engine = engine.map_err(|cause| self.trouble(cause))?;
        let known = engine.workbench().next_blocking().unwrap_or_default();
        self.known.replace(known.clone());
        let notices = cx.new(|_| Notices::new(known.clone()));
        self.notices.replace(Some(notices));
        let news = engine.workbench();
        self.engine.replace(Some(engine));
        self.follow(news, cx);
        Ok(known)
    }

    fn send(self: &Rc<Self>, command: Command, cx: &mut App) -> Task<Result<(), Refused>> {
        let is_retry = command == Command::Retry;
        let engine = self.engine.borrow();
        let answer = engine.as_ref().map(|engine| engine.send(command));
        drop(engine);
        let Some(answer) = answer else {
            if is_retry {
                let state = self.start(cx);
                self.show(state, cx);
            }
            return Task::ready(Ok(()));
        };
        let mia = self.clone();
        cx.spawn(async move |cx| match answer.get().await {
            Err(Refused::NotSaved(reason)) => {
                let trouble = mia.trouble(DataError::Unreachable(reason));
                cx.update(|cx| mia.show(Err(trouble), cx));
                Ok(())
            }
            answer => answer,
        })
    }

    /// Asks the engine something, unless the data cannot be used.
    fn ask<T>(&self, question: impl FnOnce(&Engine) -> Answer<T>) -> Option<Answer<T>> {
        self.engine.borrow().as_ref().map(question)
    }

    /// Part of a transcript, with the way to what is before it.
    fn excerpt(
        self: &Rc<Self>,
        session: SessionId,
        events: Vec<Event>,
        before: Option<Position>,
    ) -> Excerpt {
        let earlier = before.map(|before| -> Earlier {
            let mia = self.clone();
            Box::new(move |cx| {
                let page = mia.ask(|engine| engine.earlier(session, before, PAGE));
                let mia = mia.clone();
                cx.spawn(async move |_| {
                    let page = answer(page).await?;
                    Ok(mia.excerpt(session, page.events, page.earlier))
                })
            })
        });
        Excerpt { events, earlier }
    }

    /// Keeps the window, the tray and the notices up to date.
    fn follow(self: &Rc<Self>, mut news: Follower<Arc<Workbench>>, cx: &mut App) {
        let mia = self.clone();
        cx.spawn(async move |cx| {
            while let Some(workbench) = news.next().await {
                mia.known.replace(workbench.clone());
                cx.update(|cx| {
                    if let Some(tray) = &*mia.tray.borrow() {
                        tray.show(&workbench, cx);
                    }
                    if let Some(notices) = &*mia.notices.borrow() {
                        notices.update(cx, |it, cx| it.show(workbench.clone(), cx));
                    }
                    mia.show(Ok(workbench), cx);
                });
            }
        })
        .detach();
    }

    fn show(&self, state: Result<Arc<Workbench>, Trouble>, cx: &mut App) {
        let window = self.window.borrow().clone();
        if let Some(window) = window {
            // What comes last arrives when the window is gone.
            window.update(cx, |window, cx| window.show(state, cx)).ok();
        }
    }

    fn trouble(&self, cause: DataError) -> Trouble {
        let folder = self.places.data.clone();
        Trouble { cause, folder }
    }
}

fn world(places: &Places) -> World {
    World {
        data: places.data.clone(),
        run: places.run.clone(),
        program: std::env::current_exe().unwrap_or_else(|_| "mia".into()),
        agents: mia_agents::agents(),
        browser: Arc::new(Browser::new(places.data.join("browser"))),
        environment: std::env::vars_os().collect(),
        clock: Box::new(Timestamp::now),
    }
}

fn cause(error: StartError) -> DataError {
    match error {
        StartError::AlreadyRunning => DataError::InUse,
        StartError::Store(mia_store::Error::Newer { .. }) => DataError::Newer,
        StartError::Store(mia_store::Error::Damaged(reason)) => DataError::Damaged(reason),
        error => DataError::Unreachable(error.to_string()),
    }
}
