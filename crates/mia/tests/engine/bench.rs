//! mia as it is installed, but without a window.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use jiff::Timestamp;
use mia_agents::agents;
use mia_browser::Browser;
use mia_domain::*;
use mia_engine::{Engine, Follower, World};
use mock_api::MockApi;
use serde_json::json;
use tempfile::TempDir;
use uuid::Uuid;

use crate::processes::kill_all_in;

/// Far more than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(120);

pub const CLAUDE: &str = "claude";
/// A program of the user's own, which waits for a line on its terminal.
pub const OWN: &str = "own";

pub struct Bench {
    pub mock: MockApi,
    pub engine: Engine,
    workbench: Mutex<(Receiver<Arc<Workbench>>, Arc<Workbench>)>,
    root: TempDir,
    time: Arc<Mutex<Option<Timestamp>>>,
}

impl Bench {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        fs::create_dir(&home).unwrap();
        let mock = MockApi::start();
        let bench = Self::open(mock, root, Arc::default());
        fs::create_dir(home.join(".codex")).unwrap();
        let config = format!(
            r#"
            model = "gpt-6.1-sol"
            model_provider = "mock"
            check_for_update_on_startup = false
            [model_providers.mock]
            name = "mock"
            base_url = "{}/v1"
            env_key = "MOCK_API_KEY"
            wire_api = "responses"
            supports_websockets = false
            request_max_retries = 0
            stream_max_retries = 1
            [analytics]
            enabled = false
            [feedback]
            enabled = false
            [features]
            plugins = false
            "#,
            bench.mock.url()
        );
        fs::write(home.join(".codex/config.toml"), config).unwrap();
        let provider = json!({
            "baseUrl": bench.mock.url(),
            "api": "anthropic-messages",
            "apiKey": "dummy",
            "models": [{"id": "usual"}],
        });
        let usual = json!({
            "defaultProvider": "mock",
            "defaultModel": "usual",
            "retry": {"maxRetries": 1, "baseDelayMs": 10},
        });
        let onboarding = json!({
            "consumerOnboardingComplete": true,
            "enterpriseOnboardingComplete": false,
            "onboardingComplete": true,
        });
        let opencode = json!({
            "model": "anthropic/claude-sonnet-4-6",
            "update": "disable",
            "share": "disabled",
            "automations": false,
            "warming": false,
            "lsp": false,
            "formatter": false,
            "provider": {
                "anthropic": {
                    "options": {
                        "apiKey": "dummy",
                        "baseURL": format!("{}/v1", bench.mock.url()),
                    },
                },
            },
        });
        for (file, content) in [
            (
                ".pi/agent/models.json",
                json!({"providers": {"mock": provider}}),
            ),
            (".pi/agent/settings.json", usual),
            (
                ".gemini/antigravity-cli/settings.json",
                json!({"modelProvider": "gemini"}),
            ),
            (".gemini/antigravity-cli/cache/onboarding.json", onboarding),
            (".config/opencode/opencode.json", opencode),
        ] {
            let file = home.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content.to_string()).unwrap();
        }
        let opencode_retry = home.join(".config/opencode/plugins/retry");
        fs::create_dir_all(&opencode_retry).unwrap();
        fs::write(
            opencode_retry.join("server.js"),
            r#"export default { id: "test.retry", setup(ctx) { ctx.session.hook("retry", (e) => { e.decision = e.attempt > 2 ? { retry: false } : { retry: true, delay: 10 }; }); } };"#,
        )
        .unwrap();
        let environment = [
            ("HOME", home.display().to_string()),
            ("MOCK_API_KEY", "dummy".into()),
            ("ANTHROPIC_BASE_URL", bench.mock.url()),
            ("ANTHROPIC_API_KEY", "dummy".into()),
            ("CLAUDE_CODE_MAX_RETRIES", "1".into()),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
            (
                "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL",
                "1".into(),
            ),
            ("PI_OFFLINE", "1".into()),
            ("GEMINI_API_KEY", "dummy".into()),
            ("GOOGLE_GEMINI_BASE_URL", bench.mock.url()),
            ("AGY_CLI_DISABLE_AUTO_UPDATE", "true".into()),
            ("AGY_CLI_MODEL_API_MAX_RETRIES", "1".into()),
            ("OPENCODE_DISABLE_MODELS_FETCH", "1".into()),
        ];
        let environment: BTreeMap<_, _> = environment
            .into_iter()
            .map(|(name, value)| (name, Variable::Text(value)))
            .collect();
        let own = CustomAgent {
            id: agent(OWN).agent,
            name: "Own".into(),
            program: "sh".into(),
            arguments: ["-c", "read line"].map(Into::into).into(),
            mode: Mode::Terminal,
        };
        bench.does(Command::Set {
            name: AgentSettings::NAME.into(),
            value: json!({
                "agents": {
                    "claude": {"environment": environment},
                    "codex": {"environment": environment},
                    "pi": {"environment": environment},
                    "antigravity": {"environment": environment},
                    "opencode": {"environment": environment},
                },
                "custom": [own],
            }),
        });
        bench
    }

    fn open(mock: MockApi, root: TempDir, time: Arc<Mutex<Option<Timestamp>>>) -> Self {
        let clock = time.clone();
        let engine = Engine::start(World {
            data: root.path().join("data"),
            run: root.path().join("run"),
            program: env!("CARGO_BIN_EXE_mia").into(),
            agents: agents(),
            browser: Arc::new(Browser::new(root.path().join("browser"))),
            environment: env::vars_os().collect(),
            keyring: Arc::new(mia_engine::MemoryKeyring::new()),
            listens_in: false,
            clock: Box::new(move || clock.lock().unwrap().unwrap_or_else(Timestamp::now)),
        });
        let engine = engine.expect("the engine starts");
        let news = follow(engine.workbench());
        let latest = news.recv().unwrap();
        Self {
            mock,
            engine,
            workbench: Mutex::new((news, latest)),
            root,
            time,
        }
    }

    /// Sets the engine's clock, which stands still from then on, and has it look there.
    pub fn at(&self, time: &str) -> Timestamp {
        let parsed: Timestamp = time.parse().unwrap();
        *self.time.lock().unwrap() = Some(parsed);
        self.does(Command::Retry);
        parsed
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.path().join("data")
    }

    /// Sets the default mode of these agents while keeping their mock environment variables.
    pub fn set_agent_modes(&self, modes: &[(&str, Mode)]) {
        let mut value = self
            .sees(|wb| wb.settings.contains_key(AgentSettings::NAME))
            .settings[AgentSettings::NAME]
            .clone();
        for (name, mode) in modes {
            value["agents"][*name]["mode"] = serde_json::to_value(mode).unwrap();
        }
        self.does(Command::Set {
            name: AgentSettings::NAME.into(),
            value,
        });
    }

    /// Quits mia and starts it again.
    pub fn restart(self) -> Self {
        let Self {
            mock,
            engine,
            root,
            time,
            ..
        } = self;
        assert!(engine.quit(PATIENCE), "every agent ends");
        drop(engine);
        Self::open(mock, root, time)
    }

    #[track_caller]
    pub fn does(&self, command: impl Into<Command>) {
        self.engine.send(command).wait().expect("mia does it");
    }

    /// The workbench as soon as it is as described.
    #[track_caller]
    pub fn sees(&self, description: impl Fn(&Workbench) -> bool) -> Arc<Workbench> {
        let (news, latest) = &mut *self.workbench.lock().unwrap();
        let end = Instant::now() + PATIENCE;
        while !description(latest) {
            match news.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(news) => *latest = news,
                Err(error) => panic!("{error}, and it is {latest:#?}"),
            }
        }
        latest.clone()
    }

    /// A session as soon as it is as described.
    #[track_caller]
    pub fn sees_session(&self, id: SessionId, description: impl Fn(&Session) -> bool) -> Session {
        let workbench = self.sees(|workbench| workbench.session(id).is_some_and(&description));
        workbench.session(id).unwrap().clone()
    }

    /// Lets Claude Code's own interface begin in this folder without asking anything first.
    pub fn trust(&self, folder: &Path) {
        let config = json!({
            "hasCompletedOnboarding": true,
            "customApiKeyResponses": {"approved": ["dummy"]},
            "projects": {folder.to_str().unwrap(): {"hasTrustDialogAccepted": true}},
        });
        let file = self.root.path().join("home/.claude.json");
        fs::write(file, config.to_string()).unwrap();
    }

    /// A repository with one commit that the user trusts, in mia and in Claude Code's own
    /// interface.
    pub fn project(&self, name: &str) -> (ProjectId, PathBuf) {
        let path = self.root.path().join(name);
        fs::create_dir(&path).unwrap();
        let begin = "git init -q -b main && \
            git config user.name Lin && git config user.email lin@example.com && \
            git commit -q --allow-empty -m Begin";
        let mut shell = std::process::Command::new("sh");
        let begun = shell.current_dir(&path).args(["-c", begin]).status();
        assert!(begun.unwrap().success());
        self.trust(&path);
        self.does(ProjectCommand::Add(path.clone()));
        let is_it = |project: &&Project| project.name == name;
        let workbench = self.sees(|workbench| workbench.projects.iter().any(|it| is_it(&it)));
        let project = workbench.projects.iter().find(is_it).unwrap().id;
        let trusted = true;
        self.does(ProjectCommand::Trust { project, trusted });
        (project, path)
    }

    pub fn tell(&self, bot: BotId, text: &str) {
        self.tell_in(space(bot), text);
    }

    pub fn tell_in(&self, space: Space, text: &str) {
        let words = text.into();
        self.does(BotCommand::Tell { space, words });
    }

    /// A bot that runs Claude Code and need not ask before it does something.
    pub fn bot(&self, name: &str) -> BotId {
        self.bot_with(name, agent(CLAUDE), Mode::Chat)
    }

    pub fn bot_with(&self, name: &str, agent: AgentChoice, mode: Mode) -> BotId {
        let id = Uuid::new_v4().into();
        self.does(BotCommand::Create {
            bot: Bot {
                id,
                name: name.into(),
                position: String::new(),
                job: "Keeps the decoder fast.".into(),
                portrait: Portrait::for_new_bot(None, &[]),
                agent,
                mode: Some(mode),
                permission: PermissionMode::FullAccess,
                paused: false,
                paused_in: Default::default(),
                browser: true,
                template: None,
            },
            identity: "You are patient.".into(),
        });
        id
    }

    /// From now on these agents do the duties of every mission through template preferences.
    pub fn has_team(&self, rows: &[(Duty, &[&str])]) {
        let mut templates = TemplateSettings::default();
        for (duty, agents) in rows {
            let builtins: Vec<&str> = BUILTIN_TEMPLATES
                .iter()
                .filter(|b| b.duty == *duty)
                .map(|b| b.id)
                .collect();
            for (idx, name) in agents.iter().enumerate() {
                let choice = agent(name);
                if let Some(&id) = builtins.get(idx) {
                    templates.set_agent(id, Some(choice));
                } else {
                    templates.upsert_custom(BotTemplate {
                        id: format!("{}-{idx}", duty.name(&[])),
                        position: format!("Specialist {idx}"),
                        duty: duty.clone(),
                        job: "Works on the project.".into(),
                        identity: "You are thorough.".into(),
                        agent: Some(choice),
                        builtin: false,
                    });
                }
            }
        }
        self.does(Command::Set {
            name: TemplateSettings::NAME.into(),
            value: serde_json::to_value(templates).unwrap(),
        });
    }

    /// Kills the agent of a worker, without giving it time for anything.
    pub fn kill_worker(&self, session: SessionId) {
        let worker = self.sees_session(session, |session| session.worktree.is_some());
        kill_all_in(&worker.worktree.unwrap().folder);
    }

    /// Waits until this is in the transcript.
    #[track_caller]
    pub fn sees_entry(&self, session: SessionId, entry: &Entry) {
        let news = follow(self.engine.session(session));
        let end = Instant::now() + PATIENCE;
        loop {
            match news.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(news) if news.events.iter().any(|event| event.entry == *entry) => return,
                Ok(_) => {}
                Err(error) => panic!("{error}, and it is {:#?}", self.transcript(session)),
            }
        }
    }

    /// Starts Claude Code for the user.
    pub fn session(&self, project: ProjectId) -> SessionId {
        let id = Uuid::new_v4().into();
        self.does(SessionCommand::Start(NewSession {
            id,
            project,
            agent: agent(CLAUDE),
            mode: Some(Mode::Chat),
            permission: PermissionMode::AcceptEdits,
        }));
        id
    }

    pub fn say(&self, session: SessionId, text: &str) {
        self.does(SessionCommand::Say {
            session,
            words: text.into(),
            steer: false,
        });
    }

    pub fn transcript(&self, session: SessionId) -> Vec<Entry> {
        let news = self.engine.session(session).next_blocking().unwrap();
        news.events.into_iter().map(|event| event.entry).collect()
    }
}

/// Where a bot is as long as nobody has given it a project.
pub fn space(bot: BotId) -> Space {
    Space::without_project(bot)
}

pub fn agent(id: &str) -> AgentChoice {
    AgentChoice {
        agent: AgentId(id.into()),
        selection: Selection::default(),
    }
}

pub fn text_entry(text: &str) -> Entry {
    Entry::Passage(Passage::Text(text.into()))
}

/// Follows on a thread of its own, so that a test does not wait forever for news.
fn follow<T: Send + 'static>(mut follower: Follower<T>) -> Receiver<T> {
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
