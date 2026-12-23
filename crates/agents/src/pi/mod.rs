//! Pi.

mod chat;
mod outbox;
mod tools;
mod wire;

use std::{fs, io, path::Path, process::Command};

use mia_domain::{
    AgentId, Choice, Mode, ModelSpec, OptionKind, OptionSpec, OptionValue, PermissionMode,
};
use serde_json::{Value, json};

use crate::{
    Agent, Capabilities, Cli, Connection, OpenError, Profile, Setup, Updates, Version, View,
    reporter::Reporter,
};

pub struct Pi;

/// Runs inside Pi, which never asks for an approval by itself.
const EXTENSION: &str = include_str!("extension.js");

/// The option that all models with levels of thinking share.
const THINKING: &str = "thinking";

impl Agent for Pi {
    fn profile(&self) -> Profile {
        Profile {
            id: AgentId("pi".into()),
            name: "Pi".into(),
            program: "pi".into(),
            needs: Version(1, 11, 0),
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
        let mut command = cli.command(folder);
        command.args(["--mode", "rpc", "--no-session", "--no-mcp"]);
        extend(&mut command, folder, json!({"permission": "ask"}))?;
        let models = chat::models(command)?;
        Ok(models.into_iter().map(model).collect())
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
        let mut command = cli.command(setup.folder.path());
        command
            .args(["--mode", "rpc"])
            .args(arguments(&setup)?)
            .envs(setup.mia.access);
        let server = json!({
            "command": setup.mia.program,
            "args": ["mcp"],
            "env": {"MIA_SOCKET": "${MIA_SOCKET}", "MIA_TOKEN": "${MIA_TOKEN}"},
            // The model sees the tools at once, and need not search for them.
            "exposure": "direct",
        });
        let permission = setup.settings.permission;
        let options = json!({"permission": permission_mode(permission), "server": server});
        extend(&mut command, &setup.private, options)?;
        let is_resumed = setup.resume.is_some();
        let chat = chat::Chat::open(command, is_resumed, setup.settings, reporter)?;
        Ok(Box::new(chat))
    }
}

/// Has Pi load mia's extension, which is put into this folder.
fn extend(command: &mut Command, folder: &Path, options: Value) -> io::Result<()> {
    let extension = folder.join("mia.js");
    fs::write(&extension, EXTENSION)?;
    command
        .arg("--extension")
        .arg(extension)
        .env("MIA_PI", options.to_string());
    Ok(())
}

/// What Pi is told in either mode. None of it touches the user's own settings, which go on to
/// apply.
fn arguments(setup: &Setup) -> io::Result<Vec<String>> {
    // The user trusts the folder, so what Pi finds there counts.
    let mut arguments = vec!["--approve".to_owned()];
    let mut add = |name: &str, value: &str| arguments.extend([name.into(), value.into()]);
    if let Some(id) = &setup.resume {
        add("--session-id", id);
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
    // A model that cannot think has a single level.
    let thinking = (model.levels.len() > 1).then(|| OptionSpec {
        id: THINKING.into(),
        label: "Thinking".into(),
        kind: OptionKind::Choice(model.levels.into_iter().map(level).collect()),
        default: None,
    });
    ModelSpec {
        id: model.id,
        name: model.name,
        context_window: model.context_window,
        output_limit: model.max_tokens,
        options: Some(thinking.into_iter().collect()),
    }
}
