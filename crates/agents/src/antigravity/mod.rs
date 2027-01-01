//! Antigravity CLI. In Chat it speaks the Agent Client Protocol.

mod chat;
mod hooks;
mod terminal;

use std::{fs, io, path::Path};

use mia_domain::{
    AgentId, AgentTile, Capabilities, Mode, ModelSpec, PermissionMode, Profile, TileColor, Version,
};
use serde_json::{Value, json};

use crate::{
    Agent, Cli, Connection, OpenError, Setup, Updates, View, acp, reporter::Reporter,
    shell::WithShell,
};

pub struct Antigravity;

impl Agent for Antigravity {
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
            id: AgentId("antigravity".into()),
            name: "Antigravity CLI".into(),
            tile: AgentTile {
                letter: 'A',
                color: TileColor::Sky,
            },
            program: "agy".into(),
            needs: Some(Version(1, 6, 3)),
            guide: Some("https://antigravity.google/docs/install/?tab=cli".into()),
            terminal: Some(Capabilities {
                keeps_drafts: false,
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
        command.arg("acp");
        let (models, session) = acp::models(command, folder, &chat::Quirks)?;
        if let Some(session) = session {
            let mut command = cli.command(folder);
            command.args(["conversations", "clean", "--yes", &session]);
            // It does no harm if it stays.
            let _ = command.output();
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
        let id = self.profile().id;
        let reporter = |mode| Reporter::new(&id, mode, &setup, updates);
        match view {
            View::Chat => {
                let reporter = reporter(Mode::Chat)?;
                // The server is named when the session begins.
                prepare(&setup, &json!({}))?;
                let mut command = cli.session_command(&setup);
                command.arg("acp").arg("--add-dir").arg(&setup.private);
                if let Some(project) = &setup.project {
                    command.arg("--add-dir").arg(project.path());
                }
                let shell = cli.shell(&setup);
                let chat = chat::Chat::open(command, setup, reporter)?;
                let reporter = chat.reporter();
                // Its own interface keeps from the model what the user does there.
                Ok(Box::new(WithShell::new(chat, reporter, shell, |_, _| None)))
            }
            View::Terminal(start) => {
                if let Some(id) = &setup.resume
                    && is_lost(cli, &setup.private, id)
                {
                    return Err(OpenError::ConversationLost);
                }
                let reporter = reporter(Mode::Terminal)?;
                prepare(&setup, &terminal::servers(&setup.mia.program))?;
                let command = cli
                    .terminal_command(setup.folder.path())
                    .args(terminal::arguments(&setup))
                    .envs(setup.mia.access);
                let permission = setup.settings.permission;
                Ok(Box::new(terminal::OnTerminal::open(
                    start(command)?,
                    permission,
                    reporter,
                )))
            }
        }
    }
}

/// Whether a conversation is surely gone. Antigravity CLI would begin a new one on a terminal.
fn is_lost(cli: &Cli, folder: &Path, id: &str) -> bool {
    let mut command = cli.command(folder);
    command.args(["conversations", "list", "--limit", "0"]);
    command.output().is_ok_and(|output| {
        let list = String::from_utf8_lossy(&output.stdout);
        output.status.success() && !list.split_whitespace().any(|word| word == id)
    })
}

/// Fills the session's own folder. It is added to those that Antigravity CLI works in, and what it
/// finds there counts beside what the user and the project have set up.
fn prepare(setup: &Setup, servers: &Value) -> io::Result<()> {
    let folder = setup.private.join(".agents");
    fs::create_dir_all(&folder)?;
    let hooks = hooks::configuration(&setup.mia.program);
    fs::write(folder.join("hooks.json"), hooks.to_string())?;
    fs::write(folder.join("mcp_config.json"), servers.to_string())?;
    // They are read anew when a conversation goes on, unlike a prompt.
    fs::write(setup.private.join("AGENTS.md"), &setup.instructions)
}
