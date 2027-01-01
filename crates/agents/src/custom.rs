//! Agents that the user has added. mia knows nothing about them but how they are started.

use std::{path::Path, sync::Arc};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{
    AgentTile, Capabilities, CustomAgent, InquiryId, Mode, ModelSpec, PermissionMode, Profile,
    Response, Signal, TileColor, Update,
};

use crate::{
    Agent, Cli, Connection, Input, OpenError, Settings, Setup, Updates, View, acp,
    reporter::Reporter,
    terminal::{Manners, Pane},
};

/// Nothing is known about it.
struct NoQuirks;

impl acp::Quirks for NoQuirks {}

fn initial(name: &str) -> char {
    let mut letters = name.chars().filter(|letter| letter.is_alphanumeric());
    let first = letters.next().unwrap_or('?');
    // Those that become several stay as they are.
    let mut upper = first.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(letter), None) => letter,
        _ => first,
    }
}

impl Agent for CustomAgent {
    fn profile(&self) -> Profile {
        let chat = Capabilities {
            permissions: vec![PermissionMode::Ask, PermissionMode::FullAccess],
            keeps_drafts: true,
            takes_settings: true,
            reports_usage: false,
            has_tools: true,
            // The agent says itself once it runs whether it does.
            takes_pictures: true,
            marks_files: false,
            runs_commands: false,
        };
        // Its user can only make mia's tools known to it themself.
        let terminal = Capabilities {
            permissions: Vec::new(),
            keeps_drafts: false,
            takes_settings: false,
            reports_usage: false,
            has_tools: false,
            takes_pictures: false,
            marks_files: false,
            runs_commands: false,
        };
        Profile {
            id: self.id.clone(),
            name: self.name.clone(),
            tile: AgentTile {
                letter: initial(&self.name),
                color: TileColor::Graphite,
            },
            program: self.program.clone(),
            needs: None,
            guide: None,
            chat: (self.mode == Mode::Chat).then_some(chat),
            terminal: (self.mode == Mode::Terminal).then_some(terminal),
        }
    }

    fn models(&self, cli: &Cli, folder: &Path) -> Result<Vec<ModelSpec>, OpenError> {
        if self.mode == Mode::Terminal {
            return Ok(Vec::new());
        }
        let mut command = cli.command(folder);
        command.args(&self.arguments);
        let (models, _) = acp::models(command, folder, &NoQuirks)?;
        Ok(models)
    }

    fn open(
        &self,
        cli: &Cli,
        setup: Setup,
        view: View,
        updates: Updates,
    ) -> Result<Box<dyn Connection>, OpenError> {
        let reporter = |mode| Reporter::new(&self.id, mode, &setup, updates);
        match (view, self.mode) {
            (View::Chat, Mode::Chat) => {
                let reporter = reporter(Mode::Chat)?;
                let mut command = cli.session_command(&setup);
                command.args(&self.arguments);
                let chat = acp::Chat::open(command, setup, Box::new(NoQuirks), reporter)?;
                Ok(Box::new(chat))
            }
            (View::Terminal(start), Mode::Terminal) => {
                // Without a name for its conversation there is none to go on with.
                if setup.resume.is_some() {
                    return Err(OpenError::ConversationLost);
                }
                let reporter = reporter(Mode::Terminal)?;
                let command = cli
                    .terminal_command(setup.folder.path())
                    .args(&self.arguments)
                    .envs(setup.mia.access);
                let terminal = start(command)?;
                reporter.tell(Update::Signal(Signal::Started));
                let pane = Pane::open(terminal, reporter, Manners::default());
                Ok(Box::new(OnTerminal(pane)))
            }
            _ => Err(OpenError::NoSuchMode),
        }
    }
}

struct OnTerminal(Arc<Pane>);

impl Connection for OnTerminal {
    fn send(&self, input: Input) {
        self.0.send(input);
    }

    fn interrupt(&self) {
        self.0.interrupt();
    }

    /// It is answered on the terminal.
    fn answer(&self, _: &InquiryId, _: Response) {}

    /// The user changes them on the terminal.
    fn change(&self, _: Settings) {}

    /// mia has set up no hooks.
    fn hook(&self, _: HookInput, _: Responder<HookOutput>) {}
}

impl Drop for OnTerminal {
    fn drop(&mut self) {
        self.0.close();
    }
}
