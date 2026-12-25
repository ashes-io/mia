//! Several agents at work at the same time, each in a pane of its own.

use std::{collections::BTreeMap, fs, path::Path};

use jiff::Timestamp;
use mia_domain::*;
use mia_store::{Change, Store};
use mock_api::{Answer, MockApi};
use serde_json::json;
use uuid::Uuid;

use crate::{
    desktop::{Desktop, text},
    work::Work,
};

/// The two at the left stand below each other, and so do those at the right.
const AGENTS: [(&str, Mode); 4] = [
    ("claude", Mode::Chat),
    ("claude", Mode::Terminal),
    ("codex", Mode::Chat),
    ("pi", Mode::Chat),
];

/// Tells every agent where the mock API is, and that it may work in this folder.
fn configure(home: &Path, folder: &str, mock: &MockApi) -> AgentSettings {
    let url = mock.url();
    let claude = json!({
        "hasCompletedOnboarding": true,
        "customApiKeyResponses": {"approved": ["dummy"]},
        "projects": {folder: {"hasTrustDialogAccepted": true}},
    });
    let codex = format!(
        r#"
        model = "gpt-6.1-sol"
        model_provider = "mock"
        check_for_update_on_startup = false
        [model_providers.mock]
        name = "mock"
        base_url = "{url}/v1"
        env_key = "MOCK_API_KEY"
        wire_api = "responses"
        supports_websockets = false
        [analytics]
        enabled = false
        [feedback]
        enabled = false
        [features]
        plugins = false
        "#
    );
    let pi = json!({"providers": {"mock": {
        "baseUrl": url,
        "api": "anthropic-messages",
        "apiKey": "dummy",
        "models": [{"id": "usual"}],
    }}});
    let usual = json!({"defaultProvider": "mock", "defaultModel": "usual"});
    for (file, content) in [
        (".claude.json", claude.to_string()),
        (".codex/config.toml", codex),
        (".pi/agent/models.json", pi.to_string()),
        (".pi/agent/settings.json", usual.to_string()),
    ] {
        let file = home.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }
    let others = [("MOCK_API_KEY", "dummy".into()), ("PI_OFFLINE", "1".into())];
    let environment: BTreeMap<String, Variable> = Work::environment(mock)
        .into_iter()
        .chain(others)
        .map(|(name, value)| (name.into(), Variable::Text(value)))
        .collect();
    let preferences = |(agent, _): (&str, Mode)| {
        let preferences = AgentPreferences {
            environment: environment.clone(),
            ..Default::default()
        };
        (AgentId(agent.into()), preferences)
    };
    AgentSettings {
        agents: AGENTS.map(preferences).into(),
        ..Default::default()
    }
}

/// Each agent has something to do as soon as mia starts, and they are all on screen.
fn side_by_side(desktop: &Desktop, mock: &MockApi) {
    let folder = desktop.folder("work");
    let agents = configure(&desktop.home(), text(&folder), mock);
    let agents = serde_json::to_value(agents).unwrap();
    let project = Project {
        id: Uuid::new_v4().into(),
        name: "work".into(),
        path: folder,
        trusted: true,
        lasting_logins: false,
        leftovers: Vec::new(),
    };
    let sessions = AGENTS.map(|(agent, mode)| {
        let agent = AgentChoice {
            agent: AgentId(agent.into()),
            selection: Selection::default(),
        };
        let title = format!("A job for {}", agent.agent.0);
        let mut session =
            Session::new(Uuid::new_v4().into(), Role::Direct, agent, Timestamp::now());
        session.project = Some(project.id);
        session.mode = mode;
        session.name_after(&title);
        session.queue.add(Uuid::new_v4().into(), title.into(), None);
        session
    });
    let pane = |n: usize| json!({"Pane": {"id": n, "shows": sessions[n].id}});
    let halves = |axis: &str, parts: [serde_json::Value; 2]| {
        let parts = parts.map(|node| json!({"share": 0.5, "node": node}));
        json!({"Split": {"axis": axis, "parts": parts}})
    };
    let columns = [[0, 1], [2, 3]].map(|column| halves("Vertical", column.map(pane)));
    let window = json!({
        "knows_mia_goes_on": true,
        "panes": {"root": halves("Horizontal", columns), "recent": [0, 1, 2, 3]},
    });
    let (mut store, _) = Store::open(&desktop.data()).unwrap();
    let mut changes = vec![
        Change::Project(&project),
        Change::Setting("window", &window),
        Change::Setting(AgentSettings::NAME, &agents),
    ];
    changes.extend(sessions.iter().map(Change::Session));
    store.save(&changes).unwrap();
}

#[test]
fn four_agents_work_side_by_side_and_each_hears_what_is_said_in_its_pane() {
    let desktop = Desktop::new();
    let mock = MockApi::start();
    let answer = Answer::new().text("Half of it ").hold("done");
    mock.agent.always(answer.text("and the rest."));
    side_by_side(&desktop, &mock);

    let (_mia, window) = desktop.open();
    desktop.wait_until("mia in front", |desktop| desktop.is_in_front(&window));
    assert_eq!(mock.agent.wait_for(4).len(), 4, "all of them are at work");

    // The user goes from pane to pane and writes while everybody is at work.
    desktop.keys(&["alt+Right"]);
    desktop.types("Look at the docs");
    desktop.keys(&["Return", "alt+Left"]);
    desktop.types("Look at the tests");
    desktop.keys(&["Return"]);
    mock.release("done");

    let requests = mock.agent.wait_for(6);
    for (job, words) in [
        ("A job for claude", "Look at the tests"),
        ("A job for codex", "Look at the docs"),
    ] {
        let hears = |it: &&mock_api::Request| it.mentions(words);
        let heard: Vec<_> = requests.iter().filter(hears).collect();
        assert!(!heard.is_empty(), "nobody has heard {words:?}");
        assert!(heard.iter().all(|it| it.mentions(job)), "{words:?}");
    }
    desktop.quit();
}
