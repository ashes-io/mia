//! Claude Code.

mod chat;
mod tools;
mod wire;

use std::path::Path;

use mia_domain::{AgentId, Choice, ModelSpec, OptionKind, OptionSpec, PermissionMode};
use serde::Deserialize as _;
use serde_json::json;
use uuid::Uuid;

use crate::{
    Agent, Capabilities, Cli, Connection, OpenError, Profile, Setup, Updates, Version, View,
    reporter::Reporter,
};

pub struct Claude;

/// Speaks JSON lines on standard input and output, and asks there for approvals.
const HEADLESS: [&str; 9] = [
    "--print",
    "--verbose",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--include-partial-messages",
    "--permission-prompt-tool",
    "stdio",
];

impl Agent for Claude {
    fn profile(&self) -> Profile {
        Profile {
            id: AgentId("claude".into()),
            name: "Claude Code".into(),
            program: "claude".into(),
            needs: Version(2, 1, 357),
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
        command.args(HEADLESS).arg("--no-session-persistence");
        let (.., greeting) = chat::start(command)?;
        let models = Vec::<wire::Model>::deserialize(&greeting["models"]).unwrap_or_default();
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
        let reporter = Reporter::new(&self.profile().id, setup.resume.as_deref(), updates)?;
        let mut command = cli.command(setup.folder.path());
        command
            .args(HEADLESS)
            // Without this the user could not change to full access later.
            .arg("--allow-dangerously-skip-permissions")
            .args(arguments(&setup))
            .env("CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS", "1")
            .envs(setup.mia.access);
        let chat = chat::Chat::open(command, setup.settings, reporter)?;
        Ok(Box::new(chat))
    }
}

/// What Claude Code is told in either mode. None of it touches the user's own settings, which
/// go on to apply.
fn arguments(setup: &Setup) -> Vec<String> {
    let server = json!({"mcpServers": {"mia": {
        "type": "stdio",
        "command": setup.mia.program,
        "args": ["mcp"],
        // Its tools are there from the first turn, and the model need not search for them.
        "alwaysLoad": true,
    }}});
    let selection = &setup.settings.selection;
    let mut arguments = match &setup.resume {
        Some(id) => vec!["--resume".into(), id.clone()],
        None => vec!["--session-id".into(), Uuid::new_v4().to_string()],
    };
    let mut add = |name: &str, value: String| arguments.extend([name.into(), value]);
    add(
        "--permission-mode",
        permission_mode(setup.settings.permission).into(),
    );
    add("--mcp-config", server.to_string());
    add("--allowedTools", "mcp__mia".into());
    if let Some(model) = &selection.model {
        add("--model", model.clone());
    }
    if !selection.options.is_empty() {
        add("--settings", json!(selection.options).to_string());
    }
    if !setup.instructions.is_empty() {
        // shortcut: an argument holds 128 KB at most. Pass a file when instructions get longer.
        add("--append-system-prompt", setup.instructions.clone());
        // Otherwise a conversation that is resumed keeps the instructions it began with.
        add("--system-prompt-snapshot", "off".into());
    }
    arguments
}

fn permission_mode(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "default",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::FullAccess => "bypassPermissions",
    }
}

/// Options have the names that Claude Code's settings have, so any setting can be an option.
fn model(model: wire::Model) -> ModelSpec {
    let level = |level: String| Choice {
        label: level.clone(),
        value: level,
    };
    let levels = model.supported_effort_levels;
    let effort = (!levels.is_empty()).then(|| OptionSpec {
        id: "effortLevel".into(),
        label: "Effort".into(),
        kind: OptionKind::Choice(levels.into_iter().map(level).collect()),
        default: None,
    });
    let fast = model.supports_fast_mode.then(|| OptionSpec {
        id: "fastMode".into(),
        label: "Fast mode".into(),
        kind: OptionKind::Switch,
        default: None,
    });
    ModelSpec {
        id: model.value,
        name: model.display_name,
        context_window: None,
        output_limit: None,
        options: Some(effort.into_iter().chain(fast).collect()),
    }
}
