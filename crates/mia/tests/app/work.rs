//! Something for mia to do: a session in which Claude Code gets to work as soon as mia starts.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use jiff::Timestamp;
use mia_domain::*;
use mia_store::{Change, Store};
use mock_api::{Answer, MockApi};
use serde_json::json;
use uuid::Uuid;

use crate::desktop::Desktop;

pub struct Work {
    pub mock: MockApi,
    pub session: SessionId,
    folder: PathBuf,
}

impl Work {
    /// The agent begins to answer and is not done before `finish`. The user knows already that
    /// mia goes on without its window.
    pub fn on(desktop: &Desktop) -> Self {
        let work = Self::without_environment(desktop);
        let environment = Self::environment(&work.mock);
        let agent = AgentPreferences {
            environment: environment
                .map(|(name, value)| (name.into(), Variable::Text(value)))
                .into(),
            ..Default::default()
        };
        work.with(desktop, agent)
    }

    /// The same with another program in the place of Claude Code.
    pub fn with_program(desktop: &Desktop, program: &Path) -> Self {
        let agent = AgentPreferences {
            program: Some(program.into()),
            ..Default::default()
        };
        Self::without_environment(desktop).with(desktop, agent)
    }

    fn with(self, desktop: &Desktop, agent: AgentPreferences) -> Self {
        let agents = AgentSettings {
            agents: BTreeMap::from([(AgentId("claude".into()), agent)]),
            ..Default::default()
        };
        let agents = serde_json::to_value(agents).unwrap();
        let (mut store, _) = Store::open(&desktop.data()).unwrap();
        let setting = Change::Setting(AgentSettings::NAME, &agents);
        store.save(&[setting]).unwrap();
        self
    }

    /// What tells Claude Code where the mock API is.
    pub fn environment(mock: &MockApi) -> [(&'static str, String); 5] {
        [
            ("ANTHROPIC_BASE_URL", mock.url()),
            ("ANTHROPIC_API_KEY", "dummy".into()),
            ("CLAUDE_CODE_MAX_RETRIES", "1".into()),
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
            (
                "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL",
                "1".into(),
            ),
        ]
    }

    /// The same for a mia that has to find that out by itself.
    pub fn without_environment(desktop: &Desktop) -> Self {
        let mock = MockApi::start();
        let answer = Answer::new()
            .text("Half of it ")
            .hold("done")
            .text("and the rest.");
        mock.agent.push(answer);
        let folder = desktop.folder("work");
        let config = json!({
            "hasCompletedOnboarding": true,
            "customApiKeyResponses": {"approved": ["dummy"]},
            // Its own interface asks about this one first.
            "projects": {folder.to_str().unwrap(): {"hasTrustDialogAccepted": true}},
        });
        fs::write(desktop.home().join(".claude.json"), config.to_string()).unwrap();

        let project = Project {
            id: Uuid::new_v4().into(),
            name: "work".into(),
            path: folder.clone(),
            trusted: true,
            lasting_logins: false,
            leftovers: Vec::new(),
        };
        let claude = AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection::default(),
        };
        let id = Uuid::new_v4().into();
        let mut session = Session::new(id, Role::Direct, claude, Timestamp::now());
        session.project = Some(project.id);
        session.name_after("Speed up the parser");
        let prompt = Uuid::new_v4().into();
        session
            .queue
            .add(prompt, "Speed up the parser".into(), None);
        let window = json!({ "knows_mia_goes_on": true });
        let (mut store, _) = Store::open(&desktop.data()).unwrap();
        let changes = [
            Change::Project(&project),
            Change::Session(&session),
            Change::Setting("window", &window),
        ];
        store.save(&changes).unwrap();
        Self {
            mock,
            session: id,
            folder,
        }
    }

    /// The agent works in its own interface.
    pub fn on_a_terminal(self, desktop: &Desktop) -> Self {
        let (mut store, workbench) = Store::open(&desktop.data()).unwrap();
        let mut session = workbench.session(self.session).unwrap().clone();
        session.mode = Mode::Terminal;
        store.save(&[Change::Session(&session)]).unwrap();
        self
    }

    /// Waits until the agent is in the middle of it.
    pub fn begins(&self) {
        self.mock.agent.wait_for(1);
    }

    pub fn finish(&self) {
        self.mock.release("done");
    }

    /// What mia has stored about the session. No mia may run.
    pub fn state(&self, desktop: &Desktop) -> SessionState {
        let (_, workbench) = Store::open(&desktop.data()).unwrap();
        workbench.session(self.session).unwrap().state.clone()
    }

    /// The programs that work in the project.
    pub fn programs(&self) -> usize {
        let processes = fs::read_dir("/proc").unwrap().flatten();
        let cwd = processes.filter_map(|process| fs::read_link(process.path().join("cwd")).ok());
        cwd.filter(|cwd| *cwd == self.folder).count()
    }
}
