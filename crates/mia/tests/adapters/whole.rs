//! All of mia at work with one agent, except for its window.

use std::{collections::BTreeMap, env, fs, path::PathBuf, sync::Arc};

use jiff::Timestamp;
use mia_browser::Browser;
use mia_domain::{
    AgentChoice, AgentId, AgentSettings, Command, ProjectCommand, ProjectId, Selection, Variable,
    Workbench,
};
use mia_engine::{Engine, World};
use mock_api::{Answer, MockApi};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::bench::Subject;

/// mia with one project that the user trusts.
pub struct Whole {
    // It goes first, because the engine ends the agent.
    pub engine: Engine,
    pub mock: MockApi,
    pub project: ProjectId,
    pub folder: PathBuf,
    subject: &'static Subject,
    _root: TempDir,
}

impl Whole {
    pub fn open(subject: &'static Subject) -> Self {
        let root = tempfile::tempdir().unwrap();
        let [home, folder] = ["home", "work"].map(|name| {
            let path = root.path().join(name);
            fs::create_dir(&path).unwrap();
            path.canonicalize().unwrap()
        });
        let agents = mia_agents::agents()
            .into_iter()
            .filter(|agent| agent.profile().id.0 == subject.agent)
            .collect();
        let engine = Engine::start(World {
            data: root.path().join("data"),
            run: root.path().join("run"),
            program: env!("CARGO_BIN_EXE_mia").into(),
            agents,
            browser: Arc::new(Browser::new(root.path().join("browser"))),
            environment: env::vars_os().collect(),
            keyring: Arc::new(mia_engine::MemoryKeyring::new()),
            listens_in: false,
            clock: Box::new(Timestamp::now),
        });
        let engine = engine.expect("the engine starts");
        let does = |command: Command| engine.send(command).wait().expect("mia does it");

        let mock = MockApi::start();
        let mut environment = (subject.prepare)(&mock.url(), &home);
        environment.push(("HOME".into(), home.to_str().unwrap().into()));
        let environment: BTreeMap<_, _> = environment
            .into_iter()
            .map(|(name, value)| (name, Variable::Text(value)))
            .collect();
        does(Command::Set {
            name: AgentSettings::NAME.into(),
            value: json!({"agents": {subject.agent: {"environment": environment}}}),
        });
        does(ProjectCommand::Add(folder.clone()).into());
        let workbench = engine.workbench().next_blocking().unwrap();
        let project = workbench.projects[0].id;
        let trusted = true;
        does(ProjectCommand::Trust { project, trusted }.into());
        Self {
            engine,
            mock,
            project,
            folder,
            subject,
            _root: root,
        }
    }

    #[track_caller]
    pub fn does(&self, command: impl Into<Command>) {
        self.engine.send(command).wait().expect("mia does it");
    }

    pub fn now(&self) -> Arc<Workbench> {
        self.engine.workbench().next_blocking().unwrap()
    }

    /// The agent with the model that it takes by itself.
    pub fn agent(&self) -> AgentChoice {
        AgentChoice {
            agent: AgentId(self.subject.agent.into()),
            selection: Selection::default(),
        }
    }

    /// A move of the model: it uses one of mia's tools.
    pub fn call(&self, tool: &str, arguments: Value) -> Answer {
        let (tool, arguments) = (self.subject.tool_of_mia)(tool, arguments);
        Answer::new().call(tool, arguments)
    }
}
