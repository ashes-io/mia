//! Codex.

mod chat;
mod items;
mod server;
mod wire;

use std::path::Path;

use mia_domain::{
    AgentId, Choice, Mode, ModelSpec, OptionKind, OptionSpec, OptionValue, PermissionMode,
};
use serde::Deserialize as _;
use serde_json::{Value, json};

use crate::{
    Agent, Capabilities, Cli, Connection, OpenError, Profile, Settings, Setup, Updates, Version,
    View, reporter::Reporter,
};
use server::Server;

pub struct Codex;

/// The options that Codex's models have in common.
const EFFORT: &str = "effort";
const SERVICE_TIER: &str = "serviceTier";

impl Agent for Codex {
    fn profile(&self) -> Profile {
        Profile {
            id: AgentId("codex".into()),
            name: "Codex".into(),
            program: "codex".into(),
            needs: Version(0, 180, 0),
            chat: Some(Capabilities {
                permissions: vec![
                    PermissionMode::Ask,
                    PermissionMode::AcceptEdits,
                    PermissionMode::FullAccess,
                ],
                keeps_drafts: true,
                reports_usage: true,
                tools_from_the_start: true,
            }),
            terminal: None,
        }
    }

    fn models(&self, cli: &Cli, folder: &Path) -> Result<Vec<ModelSpec>, OpenError> {
        let mut server = Server::start(cli.command(folder))?;
        let config = config(&mut server, folder)?;
        let models = models(&mut server)?;
        let default = default_model(&config, &models);
        let mut models: Vec<_> = models
            .into_iter()
            .map(|model| describe(model, &config))
            .collect();
        match models.iter().position(|model| model.id == default) {
            Some(index) => models[..=index].rotate_right(1),
            // The user has set up a model that Codex knows nothing about.
            None => models.insert(
                0,
                ModelSpec {
                    name: default.clone(),
                    id: default,
                    context_window: None,
                    output_limit: None,
                    options: None,
                },
            ),
        }
        Ok(models)
    }

    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError> {
        let View::Chat = view else {
            return Err(OpenError::NoSuchMode);
        };
        let reporter = Reporter::new(
            &self.profile().id,
            Mode::Chat,
            setup.resume.as_deref(),
            updates,
        )?;
        let folder = setup.folder.path();
        let mut command = cli.command(folder);
        // Otherwise Codex would write this into the user's configuration as soon as it may change
        // files.
        let name = json!(folder.to_string_lossy());
        let trust = format!(r#"projects={{{name}={{trust_level="trusted"}}}}"#);
        command.args(["--config", &trust]);
        Ok(Box::new(chat::Chat::open(command, setup, reporter)?))
    }
}

/// What a thread starts with, whether it is new or not. It adds to the user's configuration, and
/// the server forgets it when it ends.
fn thread_options(setup: &Setup) -> Value {
    let access: serde_json::Map<_, _> = setup
        .mia
        .access
        .iter()
        .map(|(name, value)| ((*name).into(), json!(value)))
        .collect();
    json!({
        "cwd": setup.folder.path().to_string_lossy(),
        "config": {
            "mcp_servers.mia": {
                "command": setup.mia.program,
                "args": ["mcp"],
                "env": access,
                "default_tools_approval_mode": "approve",
                // The first turn waits for its tools, and the model gets each of them as it is,
                // instead of having to search for them or to write scripts that use them.
                "required": true,
                "omit_tools_from": ["deferred", "code_mode"],
            },
            // Lets the model ask the user something. Codex would warn that this is new.
            "features.default_mode_request_user_input": true,
            "suppress_unstable_features_warning": true,
        },
    })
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
///
/// The permission modes are the three that Codex offers itself. It has commands run in a sandbox,
/// where they can read everything, and asks when one is to run outside. Files are changed in the
/// sandbox without asking if it includes them.
fn settings(thread: &str, defaults: &Defaults, settings: &Settings) -> Value {
    let (policy, permissions) = match settings.permission {
        PermissionMode::Ask => ("on-request", ":read-only"),
        PermissionMode::AcceptEdits => ("on-request", ":workspace"),
        PermissionMode::FullAccess => ("never", ":danger-full-access"),
    };
    let selection = &settings.selection;
    let option = |id: &str, default: &Option<String>| match selection.options.get(id) {
        Some(value) => json!(value),
        None => json!(default),
    };
    json!({
        "threadId": thread,
        "approvalPolicy": policy,
        "permissions": permissions,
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

fn describe(model: wire::Model, config: &wire::Config) -> ModelSpec {
    let option =
        |id: &str, label: &str, choices: Vec<Choice>, default: Option<String>| OptionSpec {
            id: id.into(),
            label: label.into(),
            kind: OptionKind::Choice(choices),
            default: default.map(OptionValue::Text),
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
    let has_choices = |option: &OptionSpec| match &option.kind {
        OptionKind::Choice(choices) => !choices.is_empty(),
        _ => true,
    };
    ModelSpec {
        id: model.model,
        name: model.display_name,
        context_window: None,
        output_limit: None,
        options: Some(options.into_iter().filter(has_choices).collect()),
    }
}
