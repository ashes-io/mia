//! Real-desktop and real-service mission proofs: steering a four-agent mission end-to-end through
//! `mia mcp`, and surviving twenty random `SIGKILL`s of the service without losing work, joining
//! anything twice, or letting an author judge its own work.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command as Program,
    thread,
    time::{Duration, Instant},
};

use jiff::{SignedDuration, Timestamp};
use mia_domain::*;
use mia_store::{Change, Store};
use mock_api::{Answer, Message as MockMessage, MockApi, Reply, Request};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{desktop::*, tools::Tools};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cli {
    Claude,
    Codex,
    Pi,
    Antigravity,
    OpenCode,
}

impl Cli {
    fn of(request: &Request) -> Self {
        if request.tools.iter().any(|tool| tool == "call_mcp_tool")
            || request.http.path.contains("/v1beta/models/")
        {
            Self::Antigravity
        } else if request.http.path.contains("/responses")
            || request
                .tools
                .iter()
                .any(|tool| tool == "exec" || tool == "exec_command")
        {
            Self::Codex
        } else if request.tools.iter().any(|tool| tool == "shell") {
            Self::OpenCode
        } else if request.tools.iter().any(|tool| tool == "bash") {
            Self::Pi
        } else {
            Self::Claude
        }
    }

    fn mia(self, tool: &str, arguments: Value) -> Answer {
        self.mia_on(Answer::new(), tool, arguments)
    }

    fn mia_on(self, answer: Answer, tool: &str, arguments: Value) -> Answer {
        let (tool, arguments) = match self {
            Self::Antigravity => (
                "call_mcp_tool".into(),
                json!({"ServerName": "mia", "ToolName": tool, "Arguments": arguments}),
            ),
            Self::OpenCode => (format!("mia_{tool}"), arguments),
            _ => (format!("mcp__mia__{tool}"), arguments),
        };
        answer.call(tool, arguments)
    }

    fn shell(self, command: &str) -> Answer {
        let (tool, arguments) = match self {
            Self::Claude => ("Bash", json!({"command": command, "description": "Run"})),
            Self::Codex => ("exec_command", json!({"cmd": command})),
            Self::Pi => ("bash", json!({"command": command})),
            Self::Antigravity => (
                "run_command",
                json!({"CommandLine": command, "WaitMsBeforeAsync": 5000, "toolSummary": "Run"}),
            ),
            Self::OpenCode => ("shell", json!({"command": command})),
        };
        Answer::new().call(tool, arguments)
    }
}

fn git_in(folder: &Path, arguments: &[&str]) -> String {
    let output = Program::new("git")
        .current_dir(folder)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Configures all five real agent CLIs (`claude`, `codex`, `pi`, `antigravity`, `opencode`)
/// against `mock` and creates a trusted git repository before `mia` starts.
fn prepare_four_agents(
    desktop: &Desktop,
    mock: &MockApi,
    team_rows: &[(Duty, &[&str])],
) -> (ProjectId, PathBuf) {
    let home = desktop.home();
    fs::write(
        home.join(".gitconfig"),
        "[user]\n\tname = Tester\n\temail = tester@example.com\n",
    )
    .unwrap();
    let repo = desktop.folder("bundle");
    git_in(&repo, &["init", "-b", "main"]);
    git_in(&repo, &["config", "user.name", "Tester"]);
    git_in(&repo, &["config", "user.email", "tester@example.com"]);
    fs::write(repo.join("README.md"), "bundle\n").unwrap();
    git_in(&repo, &["add", "README.md"]);
    git_in(&repo, &["commit", "-m", "Initial"]);

    let claude = json!({
        "hasCompletedOnboarding": true,
        "customApiKeyResponses": {"approved": ["dummy"]},
        "projects": {repo.to_str().unwrap(): {"hasTrustDialogAccepted": true}},
    });
    fs::write(home.join(".claude.json"), claude.to_string()).unwrap();

    fs::create_dir_all(home.join(".codex")).unwrap();
    let codex = format!(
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
        mock.url()
    );
    fs::write(home.join(".codex/config.toml"), codex).unwrap();

    let pi_provider = json!({
        "baseUrl": mock.url(),
        "api": "anthropic-messages",
        "apiKey": "dummy",
        "models": [{"id": "usual"}],
    });
    let pi_settings = json!({
        "defaultProvider": "mock",
        "defaultModel": "usual",
        "retry": {"maxRetries": 1, "baseDelayMs": 10},
    });
    let agy_onboarding = json!({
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
                    "baseURL": format!("{}/v1", mock.url()),
                },
            },
        },
    });
    for (file, content) in [
        (
            ".pi/agent/models.json",
            json!({"providers": {"mock": pi_provider}}),
        ),
        (".pi/agent/settings.json", pi_settings),
        (
            ".gemini/antigravity-cli/settings.json",
            json!({"modelProvider": "gemini"}),
        ),
        (
            ".gemini/antigravity-cli/cache/onboarding.json",
            agy_onboarding,
        ),
        (".config/opencode/opencode.json", opencode),
    ] {
        let path = home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content.to_string()).unwrap();
    }
    let opencode_retry = home.join(".config/opencode/plugins/retry");
    fs::create_dir_all(&opencode_retry).unwrap();
    fs::write(
        opencode_retry.join("server.js"),
        r#"export default { id: "test.retry", setup(ctx) { ctx.session.hook("retry", (e) => { e.decision = e.attempt > 2 ? { retry: false } : { retry: true, delay: 10 }; }); } };"#,
    )
    .unwrap();

    let environment: BTreeMap<String, Variable> = [
        ("HOME", home.display().to_string()),
        ("MOCK_API_KEY", "dummy".into()),
        ("ANTHROPIC_BASE_URL", mock.url()),
        ("ANTHROPIC_API_KEY", "dummy".into()),
        ("CLAUDE_CODE_MAX_RETRIES", "1".into()),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
        (
            "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL",
            "1".into(),
        ),
        ("PI_OFFLINE", "1".into()),
        ("GEMINI_API_KEY", "dummy".into()),
        ("GOOGLE_GEMINI_BASE_URL", mock.url()),
        ("AGY_CLI_DISABLE_AUTO_UPDATE", "true".into()),
        ("AGY_CLI_MODEL_API_MAX_RETRIES", "1".into()),
        ("OPENCODE_DISABLE_MODELS_FETCH", "1".into()),
    ]
    .into_iter()
    .map(|(name, value)| (name.into(), Variable::Text(value)))
    .collect();

    let preferences = AgentPreferences {
        environment,
        ..Default::default()
    };
    let agents = AgentSettings {
        agents: ["claude", "codex", "pi", "antigravity", "opencode"]
            .into_iter()
            .map(|name| (AgentId(name.into()), preferences.clone()))
            .collect(),
        ..Default::default()
    };
    let agents = serde_json::to_value(agents).unwrap();

    let choice = |name: &str| AgentChoice {
        agent: AgentId(name.into()),
        selection: Selection::default(),
    };
    let team = Team {
        id: Uuid::new_v4().into(),
        name: "Four agents".into(),
        rows: team_rows
            .iter()
            .map(|(duty, names)| TeamRow {
                duty: duty.clone(),
                entries: names
                    .iter()
                    .map(|name| Who::Agent(choice(name)).into())
                    .collect(),
                elsewhere: true,
            })
            .collect(),
    };
    let teams = serde_json::to_value(TeamSettings {
        usual: Some(team.id),
        teams: vec![team],
        ..Default::default()
    })
    .unwrap();
    let limits = json!({"sessions": 8});
    let window = json!({"knows_mia_goes_on": true});

    let project = Project {
        id: Uuid::new_v4().into(),
        name: "bundle".into(),
        path: repo.clone(),
        trusted: true,
        lasting_logins: false,
        leftovers: Vec::new(),
    };
    let (mut store, _) = Store::open(&desktop.data()).unwrap();
    store
        .save(&[
            Change::Project(&project),
            Change::Setting(AgentSettings::NAME, &agents),
            Change::Setting(TeamSettings::NAME, &teams),
            Change::Setting(Limits::NAME, &limits),
            Change::Setting("window", &window),
        ])
        .unwrap();
    (project.id, repo)
}

#[test]
fn a_mission_is_seen_and_steered_through_mia_mcp() {
    let desktop = Desktop::new();
    let mock = MockApi::start();
    let (project, repo) = prepare_four_agents(
        &desktop,
        &mock,
        &[
            (Duty::Build, &["codex", "pi", "antigravity"]),
            (Duty::Review, &["opencode", "claude"]),
        ],
    );
    mock.agent.always(Answer::new().text("Standing by."));
    let push = |words: &str, reply: Answer| mock.agent.push_for(words, reply);

    // Ada (Claude) creates the goal and begins a Swarm mission.
    push(
        "# You are Ada",
        Cli::Claude.mia(
            "create_item",
            json!({"title": "Ship bundle", "done_means": "bolt, chip, and apex are built."}),
        ),
    );
    push(
        "# You are Ada",
        Cli::Claude.mia("begin_mission", json!({"item": 1, "formation": "swarm"})),
    );
    push("# You are Ada", Answer::new().text("Mission begun."));

    // Ada wakes with lead tools and plans three parts across `codex`, `pi`, and `antigravity`.
    push(
        "# You are Ada",
        Cli::Claude.mia(
            "add_part",
            json!({
                "title": "bolt",
                "done_means": "bolt.txt exists.",
                "owns": ["bolt.txt"],
            }),
        ),
    );
    push(
        "# You are Ada",
        Cli::Claude.mia(
            "add_part",
            json!({
                "title": "chip",
                "done_means": "chip.txt exists.",
                "owns": ["chip.txt"],
            }),
        ),
    );
    push(
        "# You are Ada",
        Cli::Claude.mia(
            "add_part",
            json!({
                "title": "apex",
                "done_means": "apex.txt exists.",
                "owns": ["apex.txt"],
            }),
        ),
    );
    push(
        "# You are Ada",
        Cli::Claude.mia(
            "add_member",
            json!({"name": "Bolt", "duty": "build", "item": 2, "who": 1, "task": "Build bolt.txt."}),
        ),
    );
    push(
        "# You are Ada",
        Cli::Claude.mia(
            "add_member",
            json!({"name": "Chip", "duty": "build", "item": 3, "who": 2, "task": "Build chip.txt."}),
        ),
    );
    push(
        "# You are Ada",
        Cli::Claude.mia(
            "add_member",
            json!({"name": "Apex", "duty": "build", "item": 4, "who": 3, "task": "Build apex.txt."}),
        ),
    );
    push(
        "# You are Ada",
        Answer::new().text("All three builders started."),
    );

    // When the user steers Ada via a board post, Ada acknowledges on the board.
    push(
        "Prioritize clean headers",
        Cli::Claude.mia("post", json!({"text": "User asked for clean headers."})),
    );
    push(
        "Prioritize clean headers",
        Answer::new().text("Noted the user's steering."),
    );

    // Bolt (Codex), Chip (Pi), and Apex (Antigravity) build their files and hold until we have
    // inspected and steered the live mission through `mia mcp`.
    push(
        "You are Bolt, a worker in Mia",
        Cli::Codex.shell("printf 'bolt-clean\\n' > bolt.txt"),
    );
    push(
        "You are Bolt, a worker in Mia",
        Cli::Codex.mia_on(
            Answer::new().hold("steered"),
            "report",
            json!({"succeeded": true, "text": "Built bolt.txt."}),
        ),
    );
    push(
        "You are Bolt, a worker in Mia",
        Answer::new().text("Bolt finished."),
    );

    push(
        "You are Chip, a worker in Mia",
        Cli::Pi.shell("printf 'chip-clean\\n' > chip.txt"),
    );
    push(
        "You are Chip, a worker in Mia",
        Cli::Pi.mia_on(
            Answer::new().hold("steered"),
            "report",
            json!({"succeeded": true, "text": "Built chip.txt."}),
        ),
    );
    push(
        "You are Chip, a worker in Mia",
        Answer::new().text("Chip finished."),
    );

    push(
        "You are Apex, a worker in Mia",
        Cli::Antigravity.shell("printf 'apex-clean\\n' > apex.txt"),
    );
    push(
        "You are Apex, a worker in Mia",
        Cli::Antigravity.mia_on(
            Answer::new().hold("steered"),
            "report",
            json!({"succeeded": true, "text": "Built apex.txt."}),
        ),
    );
    push(
        "You are Apex, a worker in Mia",
        Answer::new().text("Apex finished."),
    );

    let _mia = desktop.start(&["--debug"]);
    let mut tools = Tools::on(&desktop, &["mcp"]);
    tools.wait_for_window(&desktop);

    // Create bot Ada through the window via `mia mcp` browser tools.
    tools.clicks(r#"button "New bot""#);
    tools.fills(r#"textbox "Name""#, "Ada");
    tools.clicks(r#"button "Create Ada""#);
    tools.does(
        "mia_wait",
        json!({"at": "/bots", "present": "Ada", "seconds": 50}),
    );

    let bots = tools.does("mia_state", json!({"at": "/bots", "limit": 50_000}));
    let (ada, mut ada_bot) = bots
        .as_object()
        .unwrap()
        .iter()
        .next()
        .map(|(id, bot)| (id.clone(), bot.clone()))
        .unwrap();
    ada_bot["permission"] = json!("FullAccess");
    tools.does(
        "mia_command",
        json!({"command": {"Bot": {"Edit": ada_bot}}}),
    );
    tools.does(
        "mia_command",
        json!({"command": {"Bot": {"Join": {"bot": ada, "project": project}}}}),
    );
    tools.does(
        "mia_command",
        json!({
            "command": {
                "Bot": {
                    "Tell": {
                        "space": {"bot": ada, "project": project},
                        "words": {"text": "Ship the three-part bundle."},
                    }
                }
            }
        }),
    );

    tools.does(
        "mia_wait",
        json!({"at": "/missions", "present": "AtWork", "seconds": 50}),
    );
    tools.does(
        "mia_wait",
        json!({"at": "/sessions", "present": "Apex", "seconds": 50}),
    );
    tools.does(
        "mia_wait",
        json!({"at": "/sessions", "present": "Bolt", "seconds": 50}),
    );
    tools.does(
        "mia_wait",
        json!({"at": "/sessions", "present": "Chip", "seconds": 50}),
    );

    // Wait until Ada has finished spawning the three builders and is idle before steering her.
    let missions = tools.does("mia_state", json!({"at": "/missions", "limit": 100_000}));
    let (mission_id, mission_json) = missions.as_object().unwrap().iter().next().unwrap();
    let mission_id = mission_id.clone();
    assert_eq!(mission_json["terms"]["formation"], "Swarm");

    let sessions = tools.does("mia_state", json!({"at": "/sessions", "limit": 200_000}));
    let ada_home = sessions
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, s)| s["role"]["Home"]["project"] == json!(project))
        .map(|(id, _)| id.clone())
        .unwrap();
    tools.does(
        "mia_wait",
        json!({"at": format!("/sessions/{ada_home}/state"), "present": "Idle", "seconds": 50}),
    );

    // Open the live mission view in the window and inspect it with `browser_snapshot` and
    // `browser_screenshot`.
    tools.clicks("Ship bundle");
    tools.waits_for("Bolt");
    let outline = tools.outline();
    assert!(
        outline.contains("Bolt") && outline.contains("Chip") && outline.contains("Apex"),
        "{outline}"
    );
    let picture = tools.picture(json!({"page": "mia"}));
    assert!(picture.width() > 400 && picture.height() > 300);

    // Steer the live mission through `mia_command` (`Command::Post` as the user on the board).
    tools.does(
        "mia_command",
        json!({
            "command": {
                "Post": {
                    "mission": mission_id,
                    "words": {"text": "Prioritize clean headers"},
                    "names": [{"One": {"Bot": {"bot": ada, "project": project}}}],
                    "answers": null,
                }
            }
        }),
    );
    tools.does(
        "mia_wait",
        json!({"at": "/posts", "present": "User asked for clean headers.", "seconds": 50}),
    );
    tools.does(
        "mia_wait",
        json!({"at": format!("/sessions/{ada_home}/state"), "present": "Idle", "seconds": 50}),
    );

    // Inspect `mia_transcript`, `mia_protocol`, `mia_state`, and `mia_log` (including secret scrubbing).
    let transcript = tools.does(
        "mia_transcript",
        json!({"session": ada_home, "limit": 50_000}),
    );
    assert!(
        transcript["entries"]
            .to_string()
            .contains("Prioritize clean headers"),
        "{transcript}"
    );
    let protocol = tools.does(
        "mia_protocol",
        json!({"session": ada_home, "limit": 200_000}),
    );
    assert!(
        !protocol["entries"].as_array().unwrap().is_empty(),
        "{protocol}"
    );
    assert!(!protocol.to_string().contains(&mock.url()), "{protocol}");

    let whole_state = tools.does("mia_state", json!({"limit": 200_000}));
    assert!(
        !whole_state.to_string().contains(&mock.url()),
        "{whole_state}"
    );

    let log = tools.does("mia_log", json!({"limit": 50_000}));
    assert!(!log["entries"].as_array().unwrap().is_empty(), "{log}");

    // Order-independent responder for `Review` / `Review (2)` (`pi` & `claude`) across `#2`, `#3`, `#4`
    // and Ada's closing `end_mission` turn once all three parts have passed review and joined.
    mock.agent.respond(|request| {
        let cli = Cli::of(request);
        let turn = turn_messages(request);

        if request.mentions("## Your duty: review") {
            let latest_job = request
                .messages
                .iter()
                .rev()
                .find_map(|message| match message {
                    MockMessage::User(text) if text.contains("Judge the work on #") => {
                        Some(text.as_str())
                    }
                    _ => None,
                })?;
            let (item, name) = [(2, "bolt"), (3, "chip"), (4, "apex")]
                .into_iter()
                .find(|(_, name)| latest_job.contains(&format!("**{name}**")))?;
            if turn.iter().any(|m| {
                matches!(
                    m,
                    MockMessage::Result(t)
                        if t.contains("Your judgement counts") || t.contains("Nothing was judged")
                )
            }) {
                return Some(Answer::new().text("Judged.").into());
            }
            if !turn
                .iter()
                .any(|m| matches!(m, MockMessage::Result(t) if t.contains("LOOKED:")))
            {
                return Some(
                    cli.shell(&format!("printf 'LOOKED:' && cat {name}.txt"))
                        .into(),
                );
            }
            return Some(
                cli.mia(
                    "judge",
                    json!({
                        "item": item,
                        "passed": true,
                        "checked": format!("Verified {name}.txt."),
                    }),
                )
                .into(),
            );
        }

        if request.mentions("# You are Ada")
            && request.tools.iter().any(|t| t == "mcp__mia__end_mission")
        {
            if turn.iter().any(
                |m| matches!(m, MockMessage::Call { name, .. } if name == "mcp__mia__end_mission"),
            ) {
                return Some(Answer::new().text("Mission ended.").into());
            }
            let overview = turn.windows(2).rev().find_map(|pair| match pair {
                [MockMessage::Call { name, .. }, MockMessage::Result(out)]
                    if name == "mcp__mia__overview" =>
                {
                    Some(out.as_str())
                }
                _ => None,
            });
            let Some(overview) = overview else {
                return Some(Cli::Claude.mia("overview", json!({})).into());
            };
            if ["bolt:", "chip:", "apex:"]
                .iter()
                .any(|open| overview.contains(open))
            {
                return Some(Answer::new().text("Waiting for remaining parts.").into());
            }
            return Some(
                Cli::Claude
                    .mia("end_mission", json!({"reached": true}))
                    .into(),
            );
        }
        None
    });

    mock.release("steered");

    tools.does(
        "mia_wait",
        json!({"at": format!("/missions/{mission_id}/state"), "present": "Reached", "seconds": 50}),
    );

    // Land the mission onto `main` through the window's Inbox card via `mia mcp`.
    let mission_after = tools.does(
        "mia_state",
        json!({"at": format!("/missions/{mission_id}"), "limit": 50_000}),
    );
    let landing = mission_after["landing"].as_str().unwrap().to_owned();

    tools.does("browser_press", json!({"page": "mia", "key": "Control+1"}));
    tools.waits_for(r#"button "Merge into main""#);
    tools.clicks(r#"button "Merge into main""#);
    tools.does(
        "mia_wait",
        json!({"at": format!("/sessions/{landing}/landing"), "present": "Merged", "seconds": 50}),
    );

    // Verify all four agents participated and all three files landed onto `main`.
    let sessions = tools.does("mia_state", json!({"at": "/sessions", "limit": 300_000}));
    let agents_seen: BTreeSet<String> = sessions
        .as_object()
        .unwrap()
        .values()
        .map(|s| s["agent"]["agent"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        agents_seen,
        BTreeSet::from([
            "claude".into(),
            "codex".into(),
            "pi".into(),
            "antigravity".into(),
            "opencode".into(),
        ])
    );
    assert_eq!(
        fs::read_to_string(repo.join("bolt.txt")).unwrap(),
        "bolt-clean\n"
    );
    assert_eq!(
        fs::read_to_string(repo.join("chip.txt")).unwrap(),
        "chip-clean\n"
    );
    assert_eq!(
        fs::read_to_string(repo.join("apex.txt")).unwrap(),
        "apex-clean\n"
    );
}

fn turn_messages(request: &Request) -> &[MockMessage] {
    let start = request
        .messages
        .iter()
        .rposition(|message| {
            matches!(message, MockMessage::Assistant(_))
                || matches!(
                    message,
                    MockMessage::User(text)
                        if text.contains("<mia-message")
                            || text.contains("Go on with")
                            || text.contains("End your job with")
                )
        })
        .map_or(0, |index| index + 1);
    &request.messages[start..]
}

/// Stateful, idempotent responder for a six-part judged `Swarm` mission across all four real agent
/// CLIs (`claude`, `codex`, `pi`, `antigravity`), including a planted fault on `part-1` that is
/// caught by a reviewer, sent back, mended, and re-judged.
fn crash_safe_responder(request: &Request) -> Option<Reply> {
    let cli = Cli::of(request);
    let turn = turn_messages(request);

    // 1. Lead bot Ada (`claude`): inspects live `overview` so every action is idempotent across
    //    arbitrary `SIGKILL`s.
    if request.mentions("# You are Ada") {
        let has_lead_tools = request
            .tools
            .iter()
            .any(|tool| tool == "mcp__mia__add_part");
        let last_call = turn.iter().rev().find_map(|message| match message {
            MockMessage::Call { name, .. } => Some(name.as_str()),
            _ => None,
        });
        if matches!(
            last_call,
            Some("mcp__mia__begin_mission" | "mcp__mia__end_mission")
        ) {
            return Some(Answer::new().text("Done for now.").into());
        }
        let overview = match turn {
            [
                ..,
                MockMessage::Call { name, .. },
                MockMessage::Result(result),
            ] if name == "mcp__mia__overview" => Some(result.as_str()),
            [
                ..,
                MockMessage::Call { name, .. },
                MockMessage::Result(result),
                MockMessage::User(reminder),
            ] if name == "mcp__mia__overview" && reminder.contains("<system-reminder>") => {
                Some(result.as_str())
            }
            _ => None,
        };
        let Some(overview) = overview else {
            return Some(cli.mia("overview", json!({})).into());
        };

        if !overview.contains("The mission that you lead:") {
            if !overview.contains("#1 Release bundle:") {
                return Some(
                    cli.mia(
                        "create_item",
                        json!({
                            "title": "Release bundle",
                            "done_means": "All six parts hold good-1 through good-6.",
                        }),
                    )
                    .into(),
                );
            }
            return Some(
                cli.mia("begin_mission", json!({"item": 1, "formation": "swarm"}))
                    .into(),
            );
        }
        if !has_lead_tools {
            return Some(Answer::new().text("Waiting for lead renewal.").into());
        }

        // Add all six parts before spawning any builder so open items cannot disappear prematurely.
        if !overview.contains("- Builder1:") {
            for k in 1..=6 {
                if !overview.contains(&format!("part-{k}:")) {
                    return Some(
                        cli.mia(
                            "add_part",
                            json!({
                                "title": format!("part-{k}"),
                                "done_means": format!("part-{k}.txt holds good-{k}."),
                                "owns": [format!("part-{k}.txt")],
                                "judges": ["review"],
                            }),
                        )
                        .into(),
                    );
                }
            }
        }

        for k in 1..=6 {
            if !overview.contains(&format!("- Builder{k}:")) {
                let who = ((k - 1) % 3) + 1;
                return Some(
                    cli.mia(
                        "add_member",
                        json!({
                            "name": format!("Builder{k}"),
                            "duty": "build",
                            "item": k + 1,
                            "who": who,
                            "task": format!("Write part-{k}.txt."),
                        }),
                    )
                    .into(),
                );
            }
        }

        if (1..=6).any(|k| overview.contains(&format!("part-{k}:"))) {
            return Some(Answer::new().text("Builders and judges at work.").into());
        }
        return Some(cli.mia("end_mission", json!({"reached": true})).into());
    }

    // 2. Builders `Builder1`..`Builder6` (`codex`, `pi`, `antigravity`).
    for k in 1..=6 {
        if request.mentions(&format!("You are Builder{k}, a worker in Mia")) {
            let wanted = if k == 1 && !request.mentions("Write good-1 instead of bad-1") {
                "bad-1".to_owned()
            } else {
                format!("good-{k}")
            };
            let reported = turn.iter().any(|message| {
                matches!(
                    message,
                    MockMessage::Result(text)
                        if text.contains("handed in")
                            || text.contains("already has your report")
                )
            });
            if reported {
                return Some(Answer::new().text("Handed in.").into());
            }
            let built = turn.iter().any(
                |message| matches!(message, MockMessage::Result(text) if text.contains("BUILT_OK")),
            );
            if !built {
                let cmd = format!("printf '{wanted}\\n' > part-{k}.txt && echo BUILT_OK");
                return Some(cli.shell(&cmd).into());
            }
            return Some(
                cli.mia(
                    "report",
                    json!({
                        "succeeded": true,
                        "text": format!("Wrote {wanted} to part-{k}.txt."),
                    }),
                )
                .into(),
            );
        }
    }

    // 3. Judges `Review` (`pi`) and `Review (2)` (`claude`): read the real file in their judge
    //    worktree and pass or fail accordingly.
    if request.mentions("## Your duty: review") {
        let latest_job = request
            .messages
            .iter()
            .rev()
            .find_map(|message| match message {
                MockMessage::User(text) if text.contains("Judge the work on #") => {
                    Some(text.as_str())
                }
                _ => None,
            });
        let Some(job) = latest_job else {
            return Some(Answer::new().text("Standing by.").into());
        };
        let Some(k) = (1..=6).find(|k| job.contains(&format!("**part-{k}**"))) else {
            return Some(Answer::new().text("Standing by.").into());
        };
        let item = k + 1;
        let judged = turn.iter().any(|message| {
            matches!(
                message,
                MockMessage::Result(text)
                    if text.contains("Your judgement counts")
                        || text.contains("Nothing was judged")
            )
        });
        if judged {
            return Some(Answer::new().text("Judged.").into());
        }
        let looked = turn.iter().rev().find_map(|message| match message {
            MockMessage::Result(text) if text.contains("LOOKED:") => Some(text.as_str()),
            _ => None,
        });
        let Some(looked) = looked else {
            return Some(
                cli.shell(&format!("printf 'LOOKED:' && cat part-{k}.txt"))
                    .into(),
            );
        };
        if looked.contains(&format!("LOOKED:good-{k}")) {
            return Some(
                cli.mia(
                    "judge",
                    json!({
                        "item": item,
                        "passed": true,
                        "checked": format!("Read part-{k}.txt and verified good-{k}."),
                    }),
                )
                .into(),
            );
        }
        return Some(
            cli.mia(
                "judge",
                json!({
                    "item": item,
                    "passed": false,
                    "checked": format!("Read part-{k}.txt and found bad-{k}."),
                    "faults": [{
                        "text": format!("Write good-{k} instead of bad-{k}"),
                        "file": format!("part-{k}.txt"),
                        "line": 1,
                    }],
                }),
            )
            .into(),
        );
    }

    Some(Answer::new().text("Idle.").into())
}

/// Inspects `mia_state` after a hard kill and sends the recovery commands a user gives to let an
/// interrupted mission go on.
fn recover_after_kill(tools: &mut Tools, project: ProjectId) -> bool {
    let state = tools.does("mia_state", json!({"limit": 500_000}));

    if let Some(missions) = state["missions"].as_object() {
        for (id, mission) in missions {
            if mission["state"] == json!({"Over": "Reached"}) {
                return true;
            }
            if mission["state"].get("Stopped").is_some() {
                let _ = tools.call(
                    "mia_command",
                    json!({"command": {"Mission": {"Continue": id}}}),
                );
            }
        }
    }

    if let Some(messages) = state["messages"].as_object() {
        let unconfirmed: Vec<String> = messages
            .iter()
            .filter(|(_, m)| m["delivery"] == "Unconfirmed")
            .map(|(id, _)| id.clone())
            .collect();
        if !unconfirmed.is_empty() {
            let _ = tools.call(
                "mia_command",
                json!({"command": {"Message": {"SendAgain": unconfirmed}}}),
            );
        }
    }

    let mut home_idle = None;
    if let Some(sessions) = state["sessions"].as_object() {
        for (id, session) in sessions {
            if let Some(queue) = session["queue"].as_array() {
                for prompt in queue {
                    if matches!(prompt["state"].as_str(), Some("Unconfirmed" | "Held"))
                        && let Some(prompt_id) = prompt["id"].as_str()
                    {
                        let _ = tools.call(
                            "mia_command",
                            json!({
                                "command": {
                                    "Session": {
                                        "SendNow": {
                                            "session": id,
                                            "prompt": prompt_id,
                                        }
                                    }
                                }
                            }),
                        );
                    }
                }
            }

            let is_home = session["role"]["Home"]["project"] == json!(project);
            let is_open_worker =
                session["role"].get("Worker").is_some() && session["verdict"].is_null();
            let interrupted = session["state"] == json!({"Stopped": {"interrupted": true}});
            if interrupted && (is_home || is_open_worker) {
                let _ = tools.call(
                    "mia_command",
                    json!({"command": {"Session": {"Resume": id}}}),
                );
            } else if is_home
                && state["missions"]
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty)
            {
                home_idle = Some((id.clone(), session["state"].clone()));
            }
        }
    }

    // If the very first kill struck before Ada even created the mission and left her idle without a
    // queued prompt, nudge her once to continue.
    if let Some((home_id, home_state)) = home_idle
        && (home_state.get("Idle").is_some()
            || home_state == json!({"Stopped": {"interrupted": false}}))
    {
        let _ = tools.call(
            "mia_command",
            json!({
                "command": {
                    "Session": {
                        "Say": {
                            "session": home_id,
                            "words": {"text": "Continue building the release bundle."},
                            "steer": false,
                        }
                    }
                }
            }),
        );
    }

    false
}

#[test]
fn twenty_hard_kills_of_the_service_lose_nothing_join_nothing_twice_and_never_let_an_author_judge()
{
    let desktop = Desktop::new();
    let mock = MockApi::start();
    let (project, repo) = prepare_four_agents(
        &desktop,
        &mock,
        &[
            (Duty::Build, &["codex", "pi", "antigravity"]),
            (Duty::Review, &["opencode", "claude"]),
        ],
    );
    let start_head = git_in(&repo, &["rev-parse", "HEAD"]).trim().to_owned();
    mock.agent.respond(crash_safe_responder);

    assert!(desktop.start(&["--debug", "start"]).ends().success());
    let mut tools = Tools::on(&desktop, &["mcp"]);

    let ada = Uuid::new_v4();
    let bot = Bot {
        id: ada.into(),
        name: "Ada".into(),
        position: "Lead".into(),
        job: "Ships the release bundle.".into(),
        portrait: Portrait::for_new_bot(None, &[]),
        agent: AgentChoice {
            agent: AgentId("claude".into()),
            selection: Selection::default(),
        },
        mode: Some(Mode::Chat),
        permission: PermissionMode::FullAccess,
        paused: false,
        paused_in: Default::default(),
        browser: false,
    };
    tools.does(
        "mia_command",
        json!({"command": {"Bot": {"Create": {"bot": bot, "identity": "You lead carefully."}}}}),
    );
    tools.does(
        "mia_command",
        json!({"command": {"Bot": {"Join": {"bot": ada, "project": project}}}}),
    );
    // Keep a future scheduled automation so the headless service stays alive across hard kills
    // even while every interrupted session is stopped waiting for recovery.
    let tomorrow = Timestamp::now() + SignedDuration::from_hours(24);
    let plan = Plan {
        name: "Tomorrow".into(),
        wake: Wake::At {
            schedule: Schedule::Once(tomorrow),
            grace: SignedDuration::from_mins(5),
        },
        instructions: "Check tomorrow.".into(),
        run_in: RunIn::Home,
        precheck: None,
    };
    tools.does(
        "mia_command",
        json!({
            "command": {
                "Automation": {
                    "Create": {
                        "id": Uuid::new_v4(),
                        "space": {"bot": ada, "project": project},
                        "plan": plan,
                    }
                }
            }
        }),
    );
    tools.does(
        "mia_command",
        json!({
            "command": {
                "Bot": {
                    "Tell": {
                        "space": {"bot": ada, "project": project},
                        "words": {"text": "Build the six-part release bundle."},
                    }
                }
            }
        }),
    );

    // Wait until the mission is live, then hit the running service with 20 deterministic-pseudo-random
    // `SIGKILL`s across active planning, building, fault rejection, mending, judging, and joining.
    tools.does(
        "mia_wait",
        json!({"at": "/missions", "present": "AtWork", "seconds": 50}),
    );

    let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;
    for nth in 1..=20 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let delay_ms = 90 + (rng % 260);
        thread::sleep(Duration::from_millis(delay_ms));

        let service = desktop.sees_service();
        service.signal("KILL");
        service.ends();

        assert!(
            desktop.start(&["--debug", "start"]).ends().success(),
            "service restart #{nth} failed"
        );
        let _ = desktop.sees_service();
        desktop.wait_until("debug mcp after restart", |_| {
            tools.call("mia_state", json!({"at": "/projects"})).is_ok()
        });
        recover_after_kill(&mut tools, project);
    }

    // Drive any remaining recovery steps until the mission reaches its goal.
    let deadline = Instant::now() + Duration::from_secs(180);
    while !recover_after_kill(&mut tools, project) {
        assert!(
            Instant::now() < deadline,
            "mission did not finish after 20 hard kills: {}",
            tools.does("mia_state", json!({"limit": 500_000}))
        );
        thread::sleep(Duration::from_millis(400));
    }

    let state = tools.does("mia_state", json!({"limit": 1_000_000}));
    let missions = state["missions"].as_object().unwrap();
    assert_eq!(missions.len(), 1, "{missions:?}");
    let (_, mission) = missions.iter().next().unwrap();
    assert_eq!(mission["state"], json!({"Over": "Reached"}));
    let mission_branch = mission["worktree"]["branch"].as_str().unwrap().to_owned();
    let landing = mission["landing"].as_str().unwrap().to_owned();

    // 1. All four real agents participated (`claude`, `codex`, `pi`, `antigravity`).
    let sessions = state["sessions"].as_object().unwrap();
    let agents_seen: BTreeSet<String> = sessions
        .values()
        .map(|s| s["agent"]["agent"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        agents_seen,
        BTreeSet::from([
            "claude".into(),
            "codex".into(),
            "pi".into(),
            "antigravity".into(),
            "opencode".into(),
        ])
    );

    // 2. Zero work lost & zero work judged by its own author (including two rounds on `part-1`!).
    let items = state["items"].as_object().unwrap();
    assert_eq!(items.len(), 7, "expected 1 goal + 6 parts, got {items:?}");
    for k in 1..=6 {
        let title = format!("part-{k}");
        let (_, item) = items
            .iter()
            .find(|(_, item)| item["title"] == title)
            .unwrap_or_else(|| panic!("missing {title} in {items:?}"));
        assert_eq!(item["state"], "Done", "{title}: {item}");

        let rounds = item["part"]["gate"]["rounds"].as_array().unwrap();
        if k == 1 {
            assert!(
                rounds.len() >= 2,
                "part-1 should have failed round 1 and passed round 2: {rounds:?}"
            );
        } else {
            assert!(!rounds.is_empty(), "{title} has no rounds: {item}");
        }

        let authors: BTreeSet<&str> = rounds
            .iter()
            .map(|round| round["by"].as_str().unwrap())
            .collect();
        let mut saw_passing_judgement = false;
        for round in rounds {
            let author = round["by"].as_str().unwrap();
            let author_agent = sessions[author]["agent"]["agent"].as_str().unwrap();
            for entry in round["judges"].as_array().unwrap() {
                let judge = entry["session"].as_str().unwrap();
                assert_ne!(
                    judge, author,
                    "{title} was judged by its own round author {author}"
                );
                assert!(
                    !authors.contains(judge),
                    "{title} was judged by an author {judge} of the same item"
                );
                let judge_agent = sessions[judge]["agent"]["agent"].as_str().unwrap();
                assert_ne!(
                    judge_agent, author_agent,
                    "{title} author agent {author_agent} judged its own work"
                );
                if let Some(faults) = entry["said"]["faults"].as_array()
                    && faults.is_empty()
                {
                    saw_passing_judgement = true;
                }
            }
        }
        assert!(
            saw_passing_judgement,
            "{title} never received a passing judgement"
        );
    }

    // 3. Zero work joined twice: check both `Joined` messages and commits on the mission branch.
    let messages = state["messages"].as_object().unwrap();
    for k in 1..=6 {
        let title = format!("part-{k}");
        let (item_id, _) = items
            .iter()
            .find(|(_, item)| item["title"] == title)
            .unwrap();
        let joined_messages = messages
            .values()
            .filter(|m| m["kind"] == "Joined" && m["item"] == json!(item_id))
            .count();
        assert_eq!(
            joined_messages, 1,
            "{title} had {joined_messages} Joined messages instead of 1"
        );
    }

    // First-parent merge commits onto the mission branch should have each part joined once.
    let subjects = git_in(
        &repo,
        &[
            "log",
            "--first-parent",
            "--format=%s",
            &format!("{start_head}..{mission_branch}"),
        ],
    );
    let commit_lines: Vec<&str> = subjects.lines().collect();
    assert_eq!(
        commit_lines.len(),
        6,
        "expected exactly 6 first-parent joins on {mission_branch}, got: {commit_lines:?}"
    );
    let unique_subjects: BTreeSet<&str> = commit_lines.iter().copied().collect();
    assert_eq!(
        unique_subjects.len(),
        6,
        "duplicate join commits: {commit_lines:?}"
    );

    // Land the mission onto `main` via `mia_command` (`Command::Changes` `Deed::Merge`) and verify
    // every file's final content on `main`.
    let head = git_in(&repo, &["rev-parse", &mission_branch])
        .trim()
        .to_owned();
    let tree = git_in(&repo, &["rev-parse", &format!("{mission_branch}^{{tree}}")])
        .trim()
        .to_owned();
    tools.does(
        "mia_command",
        json!({
            "command": {
                "Changes": {
                    "worker": landing,
                    "deed": {
                        "Merge": {
                            "seen": {"head": head, "tree": tree},
                            "message": "Land six-part release bundle",
                        }
                    }
                }
            }
        }),
    );
    for k in 1..=6 {
        let content = fs::read_to_string(repo.join(format!("part-{k}.txt"))).unwrap();
        assert_eq!(content, format!("good-{k}\n"), "part-{k}.txt on main");
    }

    assert!(desktop.start(&["quit", "--now"]).ends().success());
}
