//! Claude Code.

mod chat;
mod steps;
mod terminal;
mod tools;
mod wire;

use std::path::Path;

use mia_domain::{
    AgentId, AgentTile, Capabilities, Choice, Mode, ModelSpec, OptionKind, OptionSpec,
    PermissionMode, Profile, TileColor, Version,
};
use serde::Deserialize as _;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    Agent, Cli, Connection, Leash, OpenError, Setup, Updates, View,
    catalog::{self, CatalogEntry},
    reporter::Reporter,
    shell::WithShell,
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
            marks_files: true,
            runs_commands: true,
        };
        Profile {
            id: AgentId("claude".into()),
            name: "Claude Code".into(),
            tile: AgentTile {
                letter: 'C',
                color: TileColor::Orange,
            },
            program: "claude".into(),
            needs: Some(Version(2, 1, 357)),
            guide: Some("https://code.claude.com/docs/en/setup".into()),
            terminal: Some(Capabilities {
                takes_settings: false,
                reports_usage: false,
                runs_commands: false,
                ..chat.clone()
            }),
            chat: Some(chat),
        }
    }

    fn models(&self, cli: &Cli, folder: &Path) -> Result<Vec<ModelSpec>, OpenError> {
        let mut command = cli.command(folder);
        command.args(HEADLESS).arg("--no-session-persistence");
        let (.., greeting) = chat::start(command, &Leash::default())?;
        let models = Vec::<wire::Model>::deserialize(&greeting["models"]).unwrap_or_default();
        // Mia offers its own default choice, which omits `--model` so user configuration applies.
        let entries = models.into_iter().map(|raw| CatalogEntry::new(model(raw)));
        Ok(catalog::normalize_models(entries, None, &["default"]))
    }

    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError> {
        let id = self.profile().id;
        let reporter = |mode| Reporter::new(&id, mode, &setup, updates);
        match view {
            View::Chat => {
                let reporter = reporter(Mode::Chat)?;
                let mut command = cli.session_command(&setup);
                command
                    .args(HEADLESS)
                    // Without this the user could not change to full access later.
                    .arg("--allow-dangerously-skip-permissions")
                    .args(arguments(&setup, None))
                    .env("CLAUDE_CODE_EMIT_SESSION_STATE_EVENTS", "1");
                let shell = cli.shell(&setup);
                let chat = chat::Chat::open(command, setup.settings, &setup.leash, reporter)?;
                let reporter = chat.reporter();
                Ok(Box::new(WithShell::new(chat, reporter, shell, chat::told)))
            }
            View::Terminal(start) => {
                let reporter = reporter(Mode::Terminal)?;
                let hooks = terminal::hooks(&setup.mia.program);
                let command = cli
                    .terminal_command(setup.folder.path())
                    .args(arguments(&setup, Some(hooks)))
                    .envs(setup.mia.access);
                let permission = setup.settings.permission;
                let terminal = terminal::OnTerminal::open(start(command)?, permission, reporter);
                Ok(Box::new(terminal))
            }
        }
    }
}

/// A folder as the rules of Claude Code name it, which is `/c/Users/lin` for `C:\\Users\\lin`.
fn in_a_rule(folder: &Path) -> String {
    let folder = folder.to_string_lossy();
    if !cfg!(windows) {
        return folder.into_owned();
    }
    let folder = folder.trim_start_matches(r"\\?\").replace('\\', "/");
    match folder.split_once(':') {
        Some((drive, rest)) => format!("/{}{rest}", drive.to_lowercase()),
        None => folder,
    }
}

/// What Claude Code is told in either mode. None of it touches the user's own settings, which
/// go on to apply.
fn arguments(setup: &Setup, hooks: Option<Value>) -> Vec<String> {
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
    let mut settings = json!(selection.options);
    if let Some(project) = &setup.project {
        // This also brings the commands and skills of the project, but would ask on a terminal.
        if hooks.is_none() {
            add("--add-dir", project.path().to_string_lossy().into());
        }
        let files = format!("Read(/{}/**)", in_a_rule(project.path()));
        settings["permissions"] = json!({"allow": [files]});
    }
    if let Some(hooks) = hooks {
        settings["hooks"] = hooks;
        // The user chose theirs for another terminal than mia's, whose background it has to suit.
        settings["theme"] = "auto".into();
        // It asks about these on a terminal only. The user has trusted the folder, and one server
        // that they have rejected stays rejected.
        settings["enableAllProjectMcpServers"] = json!(true);
        if setup.settings.permission == PermissionMode::FullAccess {
            // The user has given it in mia, which says what that means.
            settings["skipDangerousModePermissionPrompt"] = json!(true);
        }
    }
    add("--settings", settings.to_string());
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

/// Claude Code has more modes than mia. Those it does not know count as the one in which the agent
/// may do the least by itself.
fn permission(mode: &str) -> PermissionMode {
    match mode {
        "acceptEdits" => PermissionMode::AcceptEdits,
        "bypassPermissions" => PermissionMode::FullAccess,
        _ => PermissionMode::Ask,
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
        sets_effort: true,
    });
    let fast = model.supports_fast_mode.then(|| OptionSpec {
        id: "fastMode".into(),
        label: "Fast mode".into(),
        kind: OptionKind::Switch,
        default: None,
        sets_effort: false,
    });
    ModelSpec {
        id: model.value,
        name: model.display_name,
        context_window: None,
        output_limit: None,
        options: Some(effort.into_iter().chain(fast).collect()),
    }
}
