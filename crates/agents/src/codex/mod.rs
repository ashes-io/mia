//! Codex.

mod conversation;
mod interface;
mod items;
mod server;
mod socket;
mod wire;

use std::{path::Path, process::Command};

use mia_domain::{
    AgentId, AgentTile, Capabilities, Choice, Mode, ModelSpec, OptionKind, OptionSpec, OptionValue,
    PermissionMode, Profile, TileColor, Version,
};
use serde::Deserialize as _;
use serde_json::{Value, json};

use crate::{
    Agent, Cli, Connection, Leash, OpenError, Settings, Setup, Updates, View,
    catalog::{self, CatalogEntry},
    program::PATIENCE,
    reporter::Reporter,
};
use conversation::Conversation;
use interface::{Interface, told};
use server::{Server, address};

pub struct Codex;

const MINIMUM: Version = Version(0, 180, 0);

/// The options that Codex's models have in common.
const EFFORT: &str = "effort";
const SERVICE_TIER: &str = "serviceTier";

/// The permission modes are the three that Codex offers itself, each with a policy for questions and
/// a profile. Codex has commands run in a sandbox, where they can read everything, and asks when
/// one is to run outside. Files are changed in the sandbox without asking if it includes them.
const PERMISSIONS: [(PermissionMode, &str, &str); 3] = [
    (PermissionMode::Ask, "on-request", ":read-only"),
    (PermissionMode::AcceptEdits, "on-request", ":workspace"),
    (PermissionMode::FullAccess, "never", ":danger-full-access"),
];

impl Agent for Codex {
    fn profile(&self) -> Profile {
        let capabilities = Capabilities {
            permissions: PERMISSIONS.map(|(mode, ..)| mode).into(),
            keeps_drafts: true,
            takes_settings: true,
            reports_usage: true,
            has_tools: true,
            takes_pictures: true,
            marks_files: false,
            runs_commands: true,
        };
        Profile {
            id: AgentId("codex".into()),
            name: "Codex".into(),
            tile: AgentTile {
                letter: 'X',
                color: TileColor::Graphite,
            },
            program: "codex".into(),
            needs: Some(MINIMUM),
            guide: Some("https://developers.openai.com/codex/cli".into()),
            chat: Some(capabilities.clone()),
            terminal: Some(Capabilities {
                runs_commands: false,
                ..capabilities
            }),
        }
    }

    fn models(&self, cli: &Cli, folder: &Path) -> Result<Vec<ModelSpec>, OpenError> {
        let version = cli.version.unwrap_or(MINIMUM).to_string();
        let mut server = Server::start(cli.command(folder), &version, &Leash::default())?;
        let config = config(&mut server, folder)?;
        let models = models(&mut server)?;
        let default = default_model(&config, &models);
        let entries = models
            .into_iter()
            .map(|model| CatalogEntry::new(describe(model, &config)));
        Ok(catalog::normalize_models(entries, Some(&default), &[]))
    }

    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError> {
        let id = self.profile().id;
        let version = cli.version.unwrap_or(MINIMUM).to_string();
        let reporter = |mode| Reporter::new(&id, mode, &setup, updates);
        let instructions = &setup.instructions;
        match view {
            View::Chat => {
                let reporter = reporter(Mode::Chat)?;
                let mut server = Server::start(command(cli, &setup), &version, &setup.leash)?;
                let thread = Thread::open(&mut server, &setup)?;
                let context = context(instructions);
                let chat = Conversation::new(server, thread, context, None, reporter);
                Ok(Box::new(chat))
            }
            View::Terminal(start) => {
                let reporter = reporter(Mode::Terminal)?;
                let socket = setup.private.join("codex.sock");
                let mut server =
                    Server::listen(command(cli, &setup), &socket, &version, &setup.leash)?;
                let thread = Thread::open(&mut server, &setup)?;
                if setup.resume.is_none() || !instructions.is_empty() {
                    server.ask("thread/inject_items", told(&thread.id, instructions))?;
                }
                let interface = cli.terminal_command(setup.folder.path()).args([
                    "resume",
                    &thread.id,
                    "--remote",
                    &address(&socket),
                ]);
                let interface = Interface::new(
                    start(interface)?,
                    instructions.clone(),
                    setup.settings.permission,
                );
                let context = json!({});
                let shared = Conversation::new(server, thread, context, Some(interface), reporter);
                Ok(Box::new(shared))
            }
        }
    }
}

/// The server, with what mia adds to the user's configuration.
fn command(cli: &Cli, setup: &Setup) -> Command {
    let variables = setup.mia.access.each_ref().map(|(name, _)| *name);
    let mut command = cli.session_command(setup);
    // Strings and lists have the same form in JSON as in TOML.
    for (key, value) in [
        ("mcp_servers.mia.command", json!(setup.mia.program)),
        ("mcp_servers.mia.args", json!(["mcp"])),
        ("mcp_servers.mia.env_vars", json!(variables)),
        (
            "mcp_servers.mia.default_tools_approval_mode",
            json!("approve"),
        ),
        // The first turn waits for its tools, and the model gets each of them as it is, instead
        // of having to search for them or to write scripts that use them.
        ("mcp_servers.mia.required", json!(true)),
        (
            "mcp_servers.mia.startup_timeout_sec",
            json!(PATIENCE.as_secs()),
        ),
        (
            "mcp_servers.mia.omit_tools_from",
            json!(["deferred", "code_mode"]),
        ),
        // Lets the model ask the user something. Codex would warn that this is new.
        ("features.default_mode_request_user_input", json!(true)),
        ("suppress_unstable_features_warning", json!(true)),
    ] {
        command.args(["--config", &format!("{key}={value}")]);
    }
    // Otherwise Codex would write this into the user's configuration as soon as it may change
    // files.
    let name = json!(setup.folder.path().to_string_lossy());
    let trust = format!(r#"projects={{{name}={{trust_level="trusted"}}}}"#);
    command.args(["--config", &trust]);
    command
}

/// A conversation that is open on a server.
struct Thread {
    id: String,
    model: String,
    defaults: Defaults,
    skills: Vec<wire::Skill>,
}

impl Thread {
    fn open(server: &mut Server, setup: &Setup) -> Result<Self, OpenError> {
        let folder = setup.folder.path();
        let defaults = Defaults::ask(server, folder)?;
        let mut options = json!({"cwd": folder.to_string_lossy()});
        let method = match &setup.resume {
            Some(id) => {
                // The id is all that can be wrong about this request.
                let known = server.ask("thread/read", json!({"threadId": id}));
                known.map_err(|error| match error {
                    OpenError::Refused(_) => OpenError::ConversationLost,
                    error => error,
                })?;
                options["threadId"] = json!(id);
                options["excludeTurns"] = json!(true);
                "thread/resume"
            }
            None => "thread/start",
        };
        let opened = server.ask(method, options)?;
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let id = text(&opened["thread"]["id"]);
        let settings = settings(&id, &defaults, &setup.settings);
        server.ask("thread/settings/update", settings)?;
        Ok(Self {
            id,
            model: text(&opened["model"]),
            defaults,
            skills: skills(server, setup),
        })
    }
}

/// The instructions go along with what is said, because a conversation that is resumed keeps
/// those that it began with. Codex shows them to the model when they have changed.
fn context(instructions: &str) -> Value {
    // shortcut: Codex cuts out the middle of what is longer than 10,000 tokens. Split the text when
    // instructions get longer.
    if instructions.is_empty() {
        json!({})
    } else {
        json!({"mia": {"kind": "application", "value": instructions}})
    }
}

/// What applies where nothing is chosen.
struct Defaults {
    model: String,
    effort: Option<String>,
    service_tier: Option<String>,
}

impl Defaults {
    fn ask(server: &mut Server, folder: &Path) -> Result<Self, OpenError> {
        let config = config(server, folder)?;
        let models = match config.model {
            Some(_) => Vec::new(),
            None => models(server)?,
        };
        Ok(Self {
            model: default_model(&config, &models),
            effort: config.model_reasoning_effort,
            service_tier: config.service_tier,
        })
    }
}

fn config(server: &mut Server, folder: &Path) -> Result<wire::Config, OpenError> {
    let mut answer = server.ask("config/read", json!({"cwd": folder.to_string_lossy()}))?;
    Ok(wire::Config::deserialize(answer["config"].take()).unwrap_or_default())
}

/// What the user can name in this conversation. None are better than no conversation.
fn skills(server: &mut Server, setup: &Setup) -> Vec<wire::Skill> {
    // Codex only looks around the folder in which it works.
    if let Some(project) = &setup.project {
        let places = [".agents/skills", ".codex/skills"].map(|it| project.path().join(it));
        let _ = server.ask("skills/extraRoots/set", json!({"extraRoots": places}));
    }
    let params = json!({"cwds": [setup.folder.path()]});
    let answer = server.ask("skills/list", params);
    let skills = answer.map(|mut answer| Vec::deserialize(answer["data"][0]["skills"].take()));
    let mut skills: Vec<wire::Skill> = skills.ok().and_then(Result::ok).unwrap_or_default();
    skills.retain(|skill| skill.enabled);
    skills
}

fn models(server: &mut Server) -> Result<Vec<wire::Model>, OpenError> {
    // shortcut: a longer list would come in pages. Ask for them when there are so many models.
    let mut answer = server.ask("model/list", json!({"limit": 1000}))?;
    Ok(Vec::deserialize(answer["data"].take()).unwrap_or_default())
}

fn default_model(config: &wire::Config, models: &[wire::Model]) -> String {
    let default = models.iter().find(|model| model.is_default);
    let default = default.or(models.first()).map(|model| model.model.clone());
    config.model.clone().or(default).unwrap_or_default()
}

/// Everything that can be changed, so that nothing is left of what was chosen before.
fn settings(thread: &str, defaults: &Defaults, settings: &Settings) -> Value {
    let mut permissions = PERMISSIONS.iter();
    let permission = permissions.find(|(mode, ..)| *mode == settings.permission);
    let (_, policy, profile) = permission.expect("every mode is among them");
    let selection = &settings.selection;
    let option = |id: &str, default: &Option<String>| match selection.options.get(id) {
        Some(value) => json!(value),
        None => json!(default),
    };
    json!({
        "threadId": thread,
        "approvalPolicy": policy,
        "permissions": profile,
        // Only here can the effort be left to the model again.
        "collaborationMode": {
            "mode": "default",
            "settings": {
                "model": selection.model.as_ref().unwrap_or(&defaults.model),
                "reasoning_effort": option(EFFORT, &defaults.effort),
                "developer_instructions": null,
            },
        },
        "serviceTier": option(SERVICE_TIER, &defaults.service_tier),
    })
}

/// Codex can be set in more ways than mia has modes. Any other counts as the one in which the agent
/// may do the least by itself.
fn permission(settings: &wire::Settings) -> PermissionMode {
    let profile = settings.active_permission_profile.as_ref();
    let mut permissions = PERMISSIONS.iter();
    let known = permissions.find(|(_, policy, id)| {
        settings.approval_policy == *policy && profile.is_some_and(|profile| profile.id == *id)
    });
    known.map_or(PermissionMode::Ask, |(mode, ..)| *mode)
}

fn describe(model: wire::Model, config: &wire::Config) -> ModelSpec {
    let option =
        |id: &str, label: &str, choices: Vec<Choice>, default: Option<String>| OptionSpec {
            id: id.into(),
            label: label.into(),
            kind: OptionKind::Choice(choices),
            default: default.map(OptionValue::Text),
            sets_effort: id == EFFORT,
        };
    let efforts = model
        .supported_reasoning_efforts
        .into_iter()
        .map(|effort| Choice {
            label: effort.reasoning_effort.clone(),
            value: effort.reasoning_effort,
        });
    let tiers = model.service_tiers.into_iter().map(|tier| Choice {
        value: tier.id,
        label: tier.name,
    });
    let effort = config.model_reasoning_effort.clone();
    let effort = effort.or(Some(model.default_reasoning_effort));
    let tier = config.service_tier.clone().or(model.default_service_tier);
    let options = [
        option(EFFORT, "Effort", efforts.collect(), effort),
        option(SERVICE_TIER, "Service tier", tiers.collect(), tier),
    ];
    ModelSpec {
        id: model.model,
        name: model.display_name,
        context_window: None,
        output_limit: None,
        options: Some(options.into()),
    }
}
