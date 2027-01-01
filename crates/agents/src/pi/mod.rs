//! Pi.

mod chat;
mod outbox;
mod terminal;
mod tools;
mod wire;

use std::{
    fs, io,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

use mia_domain::{
    AgentId, AgentTile, Capabilities, Choice, Mode, ModelSpec, OptionKind, OptionSpec, OptionValue,
    PermissionMode, Profile, TileColor, Version,
};
use serde_json::{Value, json};

use crate::{
    Agent, Cli, Connection, OpenError, Settings, Setup, Updates, View,
    catalog::{self, CatalogEntry},
    reporter::Reporter,
};

pub struct Pi;

/// mia's extension, which runs inside Pi: what both modes have in common, and what loads it in
/// each.
const COMMON: &str = include_str!("extension/common.js");
const IN_CHAT: &str = include_str!("extension/chat.js");
const ON_TERMINAL: &str = include_str!("extension/terminal.js");

/// The variable that tells the extension how to begin.
const OPTIONS: &str = "MIA_PI";

/// The option that all models with levels of thinking share.
const THINKING: &str = "thinking";

impl Agent for Pi {
    fn profile(&self) -> Profile {
        let chat = Capabilities {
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
            marks_files: false,
            runs_commands: true,
        };
        Profile {
            id: AgentId("pi".into()),
            name: "Pi".into(),
            tile: AgentTile {
                letter: 'π',
                color: TileColor::Violet,
            },
            program: "pi".into(),
            needs: Some(Version(1, 11, 0)),
            guide: Some("https://pi.dev".into()),
            terminal: Some(Capabilities {
                takes_pictures: false,
                runs_commands: false,
                ..chat.clone()
            }),
            chat: Some(chat),
        }
    }

    fn models(&self, cli: &Cli, folder: &Path) -> Result<Vec<ModelSpec>, OpenError> {
        let mut command = cli.command(folder);
        command
            .args(["--mode", "rpc", "--no-session", "--no-mcp"])
            .args(extension(folder, IN_CHAT)?)
            .env(OPTIONS, json!({"permission": "ask"}).to_string());
        let models = chat::models(command)?;
        let entries = models.into_iter().map(|raw| {
            let qualifier = split(&raw.id).map(|(provider, _)| provider.to_owned());
            CatalogEntry {
                spec: model(raw),
                qualifier,
            }
        });
        Ok(catalog::normalize_models(entries, None, &[]))
    }

    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError> {
        let id = self.profile().id;
        let resume = setup.resume.as_deref();
        let reporter = |mode| -> Result<Reporter, OpenError> {
            let reporter = Reporter::new(&id, mode, &setup, updates)?;
            reporter.set_requested_model(setup.settings.selection.model.as_deref());
            Ok(reporter)
        };
        let mut options = json!({
            "permission": permission_mode(setup.settings.permission),
            "server": {
                "command": setup.mia.program,
                "args": ["mcp"],
                "env": {"MIA_SOCKET": "${MIA_SOCKET}", "MIA_TOKEN": "${MIA_TOKEN}"},
                // The model sees the tools at once, and need not search for them.
                "exposure": "direct",
            },
        });
        let folder = setup.folder.path();
        match view {
            View::Chat => {
                let reporter = reporter(Mode::Chat)?;
                let mut command = cli.session_command(&setup);
                command
                    .args(["--mode", "rpc"])
                    // Pi begins a new conversation if this one is gone, and the extension says so.
                    .args(resume.into_iter().flat_map(|id| ["--session-id", id]))
                    .args(arguments(&setup)?)
                    .args(extension(&setup.private, IN_CHAT)?)
                    .env(OPTIONS, options.to_string());
                let is_resumed = resume.is_some();
                let chat =
                    chat::Chat::open(command, is_resumed, setup.settings, &setup.leash, reporter)?;
                Ok(Box::new(chat))
            }
            View::Terminal(start) => {
                let reporter = reporter(Mode::Terminal)?;
                let ready = setup.private.join("ready");
                // It may be there from the last time.
                let _ = fs::remove_file(&ready);
                options["ready"] = json!(ready);
                let command = cli
                    .terminal_command(folder)
                    // Pi exits before it shows anything if this conversation is gone.
                    .args(resume.into_iter().flat_map(|id| ["--session", id]))
                    .args(arguments(&setup)?)
                    .args(extension(&setup.private, ON_TERMINAL)?)
                    .env(OPTIONS, options.to_string())
                    // Pi declares its state, also where the user has switched that off.
                    .env("PI_PROGRAM_STATUS", "1")
                    .envs(setup.mia.access);
                let terminal = start(command)?;
                terminal::wait_for_start(&terminal, &ready, &setup.leash.cancel);
                let terminal = terminal::OnTerminal::open(terminal, setup.settings, reporter);
                Ok(Box::new(terminal))
            }
        }
    }
}

/// Puts mia's extension into this folder. Returns the arguments that have Pi load it.
fn extension(folder: &Path, entry: &str) -> io::Result<[String; 2]> {
    fs::write(folder.join("common.js"), COMMON)?;
    // Pi shows this name to the user.
    let file = folder.join("mia.js");
    fs::write(&file, entry)?;
    Ok(["--extension".into(), file.to_string_lossy().into()])
}

/// Where a project has what can be named after a slash, and how Pi is told. It only looks in the
/// folder in which it works.
const OF_PROJECTS: [(&str, &str); 3] = [
    ("--prompt-template", ".pi/prompts"),
    ("--skill", ".pi/skills"),
    ("--skill", ".agents/skills"),
];

/// What Pi is told in either mode. None of it touches the user's own settings, which go on to
/// apply.
fn arguments(setup: &Setup) -> io::Result<Vec<String>> {
    // The user trusts the folder, so what Pi finds there counts.
    let mut arguments = vec!["--approve".to_owned()];
    let mut add = |name: &str, value: &str| arguments.extend([name.into(), value.into()]);
    if let Some(project) = &setup.project {
        for (name, place) in OF_PROJECTS {
            let place = project.path().join(place);
            if place.is_dir() {
                add(name, &place.to_string_lossy());
            }
        }
    }
    let selection = &setup.settings.selection;
    if let Some((provider, model)) = selection.model.as_deref().and_then(split) {
        add("--provider", provider);
        add("--model", model);
    }
    if let Some(OptionValue::Text(level)) = selection.options.get(THINKING) {
        add("--thinking", level);
    }
    if !setup.instructions.is_empty() {
        let file = setup.private.join("instructions.md");
        fs::write(&file, &setup.instructions)?;
        add("--append-system-prompt", &file.to_string_lossy());
    }
    Ok(arguments)
}

/// What to order mia's extension when the settings change.
fn changes(from: &Settings, to: &Settings) -> Vec<Value> {
    let mut orders = Vec::new();
    if to.permission != from.permission {
        let mode = permission_mode(to.permission);
        orders.push(json!({"type": "permission", "permission": mode}));
    }
    if to.selection != from.selection {
        let (provider, model) = to.selection.model.as_deref().and_then(split).unzip();
        orders.push(json!({
            "type": "selection",
            "provider": provider,
            "model": model,
            "thinking": to.selection.options.get(THINKING),
        }));
    }
    orders
}

/// A model is named after its provider and itself, because several providers can offer the same.
fn split(model: &str) -> Option<(&str, &str)> {
    model.split_once('/')
}

/// The words of mia's extension.
fn permission_mode(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "ask",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::FullAccess => "fullAccess",
    }
}

fn model(model: wire::Model) -> ModelSpec {
    let level = |level: String| Choice {
        label: level.clone(),
        value: level,
    };
    let thinking = OptionSpec {
        id: THINKING.into(),
        label: "Thinking".into(),
        kind: OptionKind::Choice(model.levels.into_iter().map(level).collect()),
        default: None,
        sets_effort: true,
    };
    ModelSpec {
        id: model.id,
        name: model.name,
        context_window: model.context_window,
        output_limit: model.max_tokens,
        options: Some(vec![thinking]),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
