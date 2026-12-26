//! OpenCode (`opencode`). One loopback `opencode serve --stdio` server drives both Chat and
//! OpenCode's own terminal interface.

mod conversation;
mod server;
mod tools;

use std::{
    collections::HashMap,
    fs, io,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use mia_domain::{
    AgentId, AgentTile, Capabilities, Choice, Mode, ModelSpec, OptionKind, OptionSpec, OptionValue,
    PermissionMode, Profile, Selection, TileColor, Version,
};
use serde_json::{Value, json};

use crate::{
    Agent, Cli, Connection, Leash, OpenError, Setup, Updates, View, program::PATIENCE,
    reporter::Reporter,
};
use conversation::{Conversation, Opened};
use server::{Client, Server};

pub struct OpenCode;

const EFFORT: &str = "effort";

const LEVELS: [&str; 8] = [
    "off", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

const TUI_SERVER_PLUGIN: &str = r#"export default { id: "mia", setup() {} };"#;

const TUI_ROUTE_PLUGIN: &str = r#"export default {
  id: "mia",
  setup(ctx) {
    let last = "";
    let seenSession = false;
    let creating = false;
    const sync = async () => {
      const route = ctx.ui.router.current();
      if (!route) return;
      if (route.type === "home" && seenSession && !creating) {
        creating = true;
        try {
          const created = await ctx.client.session.create({
            location: ctx.location ? { directory: ctx.location.directory } : undefined,
          });
          const sid = created?.id ?? created?.data?.id;
          if (sid) {
            last = sid;
            ctx.ui.router.navigate({ type: "session", sessionID: sid });
            await ctx.client.session
              .update({ sessionID: sid, metadata: { mia_shown: Date.now() } })
              .catch(() => {});
          }
        } finally {
          creating = false;
        }
      } else if (route.type === "session" && route.sessionID) {
        const first = !seenSession;
        seenSession = true;
        if (route.sessionID !== last) {
          last = route.sessionID;
          const target = last;
          if (first) {
            await new Promise((resolve) => setTimeout(resolve, 100));
            if (last !== target) return;
          }
          await ctx.client.session
            .update({ sessionID: target, metadata: { mia_shown: Date.now() } })
            .catch(() => {});
        }
      }
    };
    const timer = setInterval(sync, 40);
    sync();
    return () => clearInterval(timer);
  },
};"#;

impl Agent for OpenCode {
    fn profile(&self) -> Profile {
        let capabilities = Capabilities {
            permissions: vec![
                PermissionMode::Ask,
                PermissionMode::AcceptEdits,
                PermissionMode::FullAccess,
            ],
            keeps_drafts: true,
            takes_settings: true,
            reports_usage: true,
            has_tools: true,
            takes_pictures: true,
        };
        Profile {
            id: AgentId("opencode".into()),
            name: "OpenCode".into(),
            tile: AgentTile {
                letter: 'O',
                color: TileColor::Teal,
            },
            program: "opencode".into(),
            needs: Some(Version(2, 6, 7)),
            guide: Some("https://opencode.ai/docs".into()),
            chat: Some(capabilities.clone()),
            terminal: Some(capabilities),
        }
    }

    fn models(&self, cli: &Cli, folder: &Path) -> Result<Vec<ModelSpec>, OpenError> {
        let mut command = cli.command(folder);
        command.env("OPENCODE_CONFIG_CONTENT", base_config().to_string());
        let server = Server::start(command, folder, &Leash::default())?;
        let catalog = load_catalog(&server.client)?;
        Ok(describe_models(catalog))
    }

    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError> {
        let id = self.profile().id;
        let is_terminal = matches!(view, View::Terminal(_));
        let mode = if is_terminal {
            Mode::Terminal
        } else {
            Mode::Chat
        };
        let reporter = Reporter::new(&id, mode, setup.resume.as_deref(), updates)?;

        let config = session_config(&setup, is_terminal)?;
        let mut command = cli.session_command(&setup);
        command.env("OPENCODE_CONFIG_CONTENT", config.to_string());
        let server = Server::start(command, setup.folder.path(), &setup.leash)?;
        let password = server.password.clone();
        let base_url = server.base.clone();
        let (client, events) = server.events()?;

        let catalog = load_catalog(&client)?;
        let defaults = Defaults::from_catalog(&catalog);
        let session = open_session(&client, &setup, &defaults)?;

        let terminal = match view {
            View::Chat => None,
            View::Terminal(start) => {
                let tui = cli
                    .terminal_command(setup.folder.path())
                    .args(["--server", &base_url, "--session", &session])
                    .env("OPENCODE_DISABLE_MODELS_FETCH", "1")
                    .env("OPENCODE_PASSWORD", &password);
                Some(start(tui)?)
            }
        };

        let conversation = Conversation::new(
            Opened {
                client,
                events,
                session,
                defaults,
                terminal,
            },
            setup,
            reporter,
        );
        Ok(Box::new(conversation))
    }
}

pub(crate) fn base_config() -> Value {
    json!({
        "update": "disable",
        "share": "disabled",
        "automations": false,
        "warming": false,
    })
}

fn session_config(setup: &Setup, is_terminal: bool) -> io::Result<Value> {
    let mut config = base_config();
    let [socket, token] = &setup.mia.access;
    config["mcp"] = json!({
        "servers": {
            "mia": {
                "type": "local",
                "command": [setup.mia.program, "mcp"],
                "environment": {
                    socket.0: socket.1,
                    token.0: token.1,
                },
                "codemode": false,
                "protocol": "legacy",
            },
        },
    });
    if is_terminal {
        let plugin_dir = setup.private.join("mia");
        fs::create_dir_all(&plugin_dir)?;
        fs::write(plugin_dir.join("server.js"), TUI_SERVER_PLUGIN)?;
        fs::write(plugin_dir.join("tui.js"), TUI_ROUTE_PLUGIN)?;
        config["plugins"] = json!([plugin_dir]);
    }
    Ok(config)
}

fn open_session(client: &Client, setup: &Setup, defaults: &Defaults) -> Result<String, OpenError> {
    let rules = permission_rules(setup.settings.permission, &[]);
    let chosen_model = model_ref(defaults, &setup.settings.selection);
    let session = match &setup.resume {
        Some(existing) => {
            if !existing.starts_with("ses_") {
                return Err(OpenError::ConversationLost);
            }
            let (status, body) = client.call("GET", &format!("/api/session/{existing}"), None)?;
            if status == 404 {
                return Err(OpenError::ConversationLost);
            }
            if !(200..300).contains(&status) {
                let reason = server::error_message(status, &body);
                if status == 400 && reason.contains("sessionID") {
                    return Err(OpenError::ConversationLost);
                }
                return Err(OpenError::Refused(reason));
            }
            client.ask(
                "PATCH",
                &format!("/api/session/{existing}"),
                Some(&json!({"permissions": rules})),
            )?;
            if let Some(model) = chosen_model {
                let _ = client.call(
                    "POST",
                    &format!("/api/session/{existing}/model"),
                    Some(&json!({"model": model})),
                );
            }
            existing.clone()
        }
        None => {
            let mut body = json!({
                "agent": "build",
                "permissions": rules,
            });
            if let Some(model) = chosen_model {
                body["model"] = model;
            }
            let created = client.ask("POST", "/api/session", Some(&body))?;
            created["data"]["id"]
                .as_str()
                .or_else(|| created["id"].as_str())
                .ok_or_else(|| OpenError::Refused("OpenCode returned no session ID".into()))?
                .to_owned()
        }
    };
    apply_instructions(client, &session, &setup.instructions)?;
    Ok(session)
}

pub(crate) fn apply_instructions(
    client: &Client,
    session: &str,
    instructions: &str,
) -> Result<(), OpenError> {
    let path = format!("/api/experimental/session/{session}/instructions/entries/mia");
    if instructions.is_empty() {
        let _ = client.call("DELETE", &path, None)?;
    } else {
        client.ask("PUT", &path, Some(&json!({"value": instructions})))?;
    }
    Ok(())
}

pub(crate) fn permission_rules(mode: PermissionMode, session_allows: &[(String, String)]) -> Value {
    if mode == PermissionMode::FullAccess {
        return json!([{"action": "*", "resource": "*", "effect": "allow"}]);
    }
    let mut rules = vec![
        json!({"action": "*", "resource": "*", "effect": "ask"}),
        json!({"action": "read", "resource": "*", "effect": "allow"}),
        json!({"action": "glob", "resource": "*", "effect": "allow"}),
        json!({"action": "grep", "resource": "*", "effect": "allow"}),
        json!({"action": "list", "resource": "*", "effect": "allow"}),
        json!({"action": "read", "resource": "*.env", "effect": "ask"}),
        json!({"action": "read", "resource": "*.env.*", "effect": "ask"}),
        json!({"action": "read", "resource": "*.env.example", "effect": "allow"}),
        json!({"action": "question", "resource": "*", "effect": "allow"}),
        json!({"action": "todowrite", "resource": "*", "effect": "allow"}),
        json!({"action": "todoread", "resource": "*", "effect": "allow"}),
        json!({"action": "mia_*", "resource": "*", "effect": "allow"}),
    ];
    if mode == PermissionMode::AcceptEdits {
        rules.push(json!({"action": "edit", "resource": "*", "effect": "allow"}));
    }
    for (action, resource) in session_allows {
        rules.push(json!({"action": action, "resource": resource, "effect": "allow"}));
    }
    Value::Array(rules)
}

pub(crate) struct Defaults {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub windows: HashMap<String, u64>,
    pub mcp_servers: Vec<String>,
}

impl Defaults {
    fn from_catalog(catalog: &Catalog) -> Self {
        let windows = catalog
            .models
            .iter()
            .filter_map(|m| {
                let window = m.context.filter(|&n| n > 0)?;
                Some((format!("{}/{}", m.provider_id, m.id), window))
            })
            .collect();
        Self {
            model: catalog.default_model.clone(),
            effort: catalog.default_variant.clone(),
            windows,
            mcp_servers: catalog.mcp_servers.clone(),
        }
    }
}

pub(crate) fn model_ref(defaults: &Defaults, selection: &Selection) -> Option<Value> {
    let full = selection.model.as_deref().or(defaults.model.as_deref())?;
    let (provider, id) = full.split_once('/')?;
    let effort = match selection.options.get(EFFORT) {
        Some(OptionValue::Text(level)) => Some(level.as_str()),
        None if selection.model.is_none() => defaults.effort.as_deref(),
        _ => None,
    };
    let mut model = json!({
        "providerID": provider,
        "id": id,
    });
    if let Some(level) = effort {
        model["variant"] = json!(to_opencode_variant(level));
    }
    Some(model)
}

struct RawModel {
    provider_id: String,
    provider_name: String,
    id: String,
    name: String,
    context: Option<u64>,
    output: Option<u64>,
    variants: Vec<String>,
    default_variant: Option<String>,
}

impl RawModel {
    fn from_json(value: &Value) -> Option<Self> {
        let provider_id = value["providerID"].as_str()?.to_owned();
        let id = value["id"].as_str()?.to_owned();
        let name = value["name"].as_str().unwrap_or(&id).to_owned();
        let provider_name = value["providerName"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let variants = match &value["variants"] {
            Value::Array(items) => items
                .iter()
                .filter_map(|it| it.as_str().or_else(|| it["id"].as_str()).map(str::to_owned))
                .collect(),
            Value::Object(map) => map.keys().cloned().collect(),
            _ => Vec::new(),
        };
        let default_variant = value["experimental"]["defaultVariant"]
            .as_str()
            .map(str::to_owned);
        Some(Self {
            provider_id,
            provider_name,
            id,
            name,
            context: value["limit"]["context"].as_u64(),
            output: value["limit"]["output"].as_u64(),
            variants,
            default_variant,
        })
    }
}

pub(crate) struct Catalog {
    models: Vec<RawModel>,
    pub default_model: Option<String>,
    pub default_variant: Option<String>,
    pub mcp_servers: Vec<String>,
}

pub(crate) fn load_catalog(client: &Client) -> Result<Catalog, OpenError> {
    let deadline = Instant::now() + PATIENCE;
    let mut plugins_ready_at: Option<Instant> = None;
    let models = loop {
        let plugins = client.ask("GET", "/api/plugin", None)?;
        let has_plugins = plugins["data"].as_array().is_some_and(|it| !it.is_empty());
        if has_plugins && plugins_ready_at.is_none() {
            plugins_ready_at = Some(Instant::now());
        }
        let raw = client.ask("GET", "/api/model", None)?;
        let list: Vec<RawModel> = raw["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(RawModel::from_json)
            .collect();
        if has_plugins
            && (!list.is_empty()
                || plugins_ready_at.is_some_and(|since| since.elapsed() >= Duration::from_secs(2)))
        {
            break list;
        }
        if Instant::now() >= deadline {
            return Err(OpenError::TimedOut);
        }
        thread::sleep(Duration::from_millis(20));
    };

    let config = client.ask("GET", "/api/config", None)?;
    let cfg_model = &config["data"]["model"];
    let model_name = cfg_model["model"]
        .as_str()
        .or_else(|| cfg_model["id"].as_str());
    let configured = match (cfg_model["providerID"].as_str(), model_name) {
        (Some(provider), Some(model)) if !provider.is_empty() && !model.is_empty() => {
            Some(format!("{provider}/{model}"))
        }
        _ => None,
    };
    let default_variant = cfg_model["variant"]
        .as_str()
        .filter(|it| !it.is_empty())
        .map(to_mia_level);
    let mcp_servers = config["data"]["mcp"]["servers"]
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();

    let fallback = match configured {
        Some(_) => None,
        None => {
            let def = client.ask("GET", "/api/model/default", None)?;
            match (
                def["data"]["providerID"].as_str(),
                def["data"]["modelID"].as_str(),
            ) {
                (Some(provider), Some(model)) => Some(format!("{provider}/{model}")),
                _ => None,
            }
        }
    };
    Ok(Catalog {
        models,
        default_model: configured.or(fallback),
        default_variant,
        mcp_servers,
    })
}

fn describe_models(catalog: Catalog) -> Vec<ModelSpec> {
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for model in &catalog.models {
        *name_counts.entry(&model.name).or_default() += 1;
    }
    let default_id = catalog.default_model.clone();
    let configured_variant = catalog.default_variant;
    let mut specs: Vec<ModelSpec> = catalog
        .models
        .iter()
        .map(|model| {
            let full_id = format!("{}/{}", model.provider_id, model.id);
            let name = if name_counts.get(model.name.as_str()).copied().unwrap_or(0) > 1
                && !model.provider_name.is_empty()
            {
                format!("{} ({})", model.name, model.provider_name)
            } else {
                model.name.clone()
            };
            let mut levels: Vec<(usize, String)> = model
                .variants
                .iter()
                .map(|variant| to_mia_level(variant))
                .filter_map(|level| {
                    let rank = LEVELS.iter().position(|known| *known == level)?;
                    Some((rank, level))
                })
                .collect();
            levels.sort_by_key(|(rank, _)| *rank);
            levels.dedup_by(|a, b| a.1 == b.1);
            let choices: Vec<Choice> = levels
                .into_iter()
                .map(|(_, value)| Choice {
                    label: value.clone(),
                    value,
                })
                .collect();
            let model_default = if default_id.as_deref() == Some(full_id.as_str())
                && configured_variant.is_some()
            {
                configured_variant.clone()
            } else {
                model.default_variant.as_deref().map(to_mia_level)
            };
            let default = model_default
                .filter(|level| choices.iter().any(|choice| choice.value == *level))
                .map(OptionValue::Text);
            let effort = (choices.len() > 1).then(|| OptionSpec {
                id: EFFORT.into(),
                label: "Effort".into(),
                kind: OptionKind::Choice(choices),
                default,
                sets_effort: true,
            });
            ModelSpec {
                id: full_id,
                name,
                context_window: model.context.filter(|&n| n > 0),
                output_limit: model.output.filter(|&n| n > 0),
                options: Some(effort.into_iter().collect()),
            }
        })
        .collect();

    if let Some(default) = default_id {
        match specs.iter().position(|spec| spec.id == default) {
            Some(index) => specs[..=index].rotate_right(1),
            None => specs.insert(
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
    }
    specs
}

pub(crate) fn to_mia_level(variant: &str) -> String {
    match variant {
        "none" => "off".into(),
        other => other.into(),
    }
}

pub(crate) fn to_opencode_variant(level: &str) -> &str {
    match level {
        "off" => "none",
        other => other,
    }
}
