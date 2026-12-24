//! mia with its window: the engine works, the window shows what it knows and tells it what the
//! user wants.

use std::{
    cell::{OnceCell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{App, AppContext as _, Task, WeakEntity};
use jiff::Timestamp;
use mia_domain::{
    AgentId, AgentSettings, AutomationId, BotFile, BotId, Command, Event, Installation, ModelSpec,
    Obstacle, Profile, Refused, Run, SessionId, Workbench,
};
use mia_engine::{Answer, Engine, Position, StartError, World};
use mia_ui::{Assets, Cause, Closeup, Earlier, Excerpt, Host, MainWindow, News, Trouble};

/// How many entries of a transcript are fetched with each step back.
const PAGE: u32 = 100;

struct Mia {
    /// Where its data is.
    folder: PathBuf,
    /// `None` while the data cannot be used.
    engine: RefCell<Option<Engine>>,
    window: OnceCell<WeakEntity<MainWindow>>,
}

/// The mia that the window sees.
struct Behind(Rc<Mia>);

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

    fn folder(&self) -> &Path {
        &self.0.folder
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

    fn files(&self, bot: BotId, cx: &mut App) -> Task<Result<BTreeMap<BotFile, String>, Refused>> {
        let folder = self.0.ask(|engine| engine.bot_folder(bot));
        cx.background_spawn(async move {
            let files = answer(folder).await?.files();
            files.map_err(|error| Refused::Unreadable(error.to_string()))
        })
    }
}

/// The answer to a question, or that there is nobody to answer it.
async fn answer<T>(answer: Option<Answer<T>>) -> Result<T, Refused> {
    answer.ok_or(Refused::Quitting)?.get().await
}

/// Runs mia until the user closes its window and every agent has ended.
pub fn run(folder: PathBuf) {
    let mia = Rc::new(Mia {
        folder,
        engine: RefCell::default(),
        window: OnceCell::new(),
    });
    let running = mia.clone();
    gpui_kit::application()
        .with_assets(Assets)
        .run(move |cx| running.open_window(cx));
    // Ending the agents can take longer than an application has while it closes.
    mia.engine.take();
}

impl Mia {
    fn open_window(self: Rc<Self>, cx: &mut App) {
        mia_ui::init(cx);
        let state = self.start();
        let opening = MainWindow::open(state, Behind(self.clone()), cx);
        cx.spawn(async move |cx| match opening.await {
            Ok(window) => cx.update(|cx| {
                self.window.get_or_init(|| window.downgrade());
                self.keep_window_up_to_date(cx);
            }),
            Err(error) => {
                eprintln!("mia cannot open its window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    }

    /// Starts the engine and says what it knows.
    fn start(&self) -> Result<Arc<Workbench>, Trouble> {
        let engine = Engine::start(world(&self.folder)).map_err(cause);
        let engine = engine.map_err(|cause| self.trouble(cause))?;
        let known = engine.workbench().next_blocking().unwrap_or_default();
        self.engine.replace(Some(engine));
        Ok(known)
    }

    fn send(self: &Rc<Self>, command: Command, cx: &mut App) -> Task<Result<(), Refused>> {
        let is_retry = command == Command::Retry;
        let engine = self.engine.borrow();
        let answer = engine.as_ref().map(|engine| engine.send(command));
        drop(engine);
        let Some(answer) = answer else {
            if is_retry {
                match self.start() {
                    Ok(_) => self.keep_window_up_to_date(cx),
                    Err(trouble) => self.show(Err(trouble), cx),
                }
            }
            return Task::ready(Ok(()));
        };
        let mia = self.clone();
        cx.spawn(async move |cx| match answer.get().await {
            Err(Refused::NotSaved(reason)) => {
                let trouble = mia.trouble(Cause::Unreachable(reason));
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

    fn keep_window_up_to_date(self: &Rc<Self>, cx: &mut App) {
        let Some(mut news) = self.engine.borrow().as_ref().map(Engine::workbench) else {
            return;
        };
        let mia = self.clone();
        cx.spawn(async move |cx| {
            while let Some(workbench) = news.next().await {
                cx.update(|cx| mia.show(Ok(workbench), cx));
            }
        })
        .detach();
    }

    fn show(&self, state: Result<Arc<Workbench>, Trouble>, cx: &mut App) {
        if let Some(window) = self.window.get() {
            // What comes last arrives when the window is gone.
            window.update(cx, |window, cx| window.show(state, cx)).ok();
        }
    }

    fn trouble(&self, cause: Cause) -> Trouble {
        let folder = self.folder.clone();
        Trouble { cause, folder }
    }
}

fn world(folder: &Path) -> World {
    World {
        data: folder.into(),
        run: dirs::runtime_dir().map_or_else(|| folder.join("run"), |run| run.join("mia")),
        program: std::env::current_exe().unwrap_or_else(|_| "mia".into()),
        agents: mia_agents::agents(),
        environment: std::env::vars_os().collect(),
        clock: Box::new(Timestamp::now),
    }
}

fn cause(error: StartError) -> Cause {
    match error {
        StartError::AlreadyRunning => Cause::InUse,
        StartError::Store(mia_store::Error::Newer { .. }) => Cause::Newer,
        StartError::Store(mia_store::Error::Damaged(reason)) => Cause::Damaged(reason),
        error => Cause::Unreachable(error.to_string()),
    }
}
