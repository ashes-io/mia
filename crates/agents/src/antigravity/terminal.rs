//! Antigravity CLI with its own interface. What it is doing it declares to the terminal; in which
//! conversation it is it tells its hooks.

use std::{
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{InquiryId, PermissionMode, Response, TrustedFolder, Update};
use mia_terminal::{Key, Terminal};
use serde_json::{Value, json};

use super::hooks::{self, PRE_INVOCATION, PRE_TOOL_USE, Report, STOP};
use crate::{
    Connection, Input, Settings, Setup,
    reporter::Reporter,
    terminal::{Manners, Pane, press_enter},
};

/// Not an event of Antigravity CLI's: it starts mia's server.
const SERVER: &str = "Server";

/// How long it may take to start that server.
const PATIENCE: Duration = Duration::from_secs(5);

/// mia's own server, in the form that the configuration has. It reports before it starts.
pub fn servers(mia: &Path) -> Value {
    let mia = hooks::quoted(mia);
    let command = format!("{mia} hook {SERVER} < /dev/null; exec {mia} mcp");
    json!({"mcpServers": {"mia": {"command": "sh", "args": ["-c", command]}}})
}

/// What Antigravity CLI is told on its command line.
pub fn arguments(setup: &Setup) -> Vec<String> {
    let project = setup.project.as_ref().map(TrustedFolder::path);
    let folders: Vec<_> = [setup.folder.path(), &setup.private]
        .into_iter()
        .chain(project)
        .collect();
    // They count for this session alone, and go before the user's own.
    let own = json!({
        "trustedWorkspaces": folders,
        // The user may have chosen another mode for themself, or to begin with the list of all
        // conversations, in which nobody can type a prompt.
        "agentMode": "",
        "agentViewOnStart": false,
    });
    let mut arguments = vec!["--no-server".to_owned()];
    let mut add = |name: &str, value: &str| arguments.extend([name.into(), value.into()]);
    for folder in &folders[1..] {
        add("--add-dir", &folder.to_string_lossy());
    }
    add("--settings", &own.to_string());
    if let Some(id) = &setup.resume {
        add("--conversation", id);
    }
    let selection = &setup.settings.selection;
    if let Some(model) = &selection.model {
        add("--model", model);
    }
    if let Some(mia_domain::OptionValue::Text(level)) = selection.options.get("thought_level") {
        add("--effort", level);
    }
    match setup.settings.permission {
        PermissionMode::Ask => {}
        PermissionMode::AcceptEdits => add("--mode", "accept-edits"),
        PermissionMode::FullAccess => arguments.push("--dangerously-skip-permissions".into()),
    }
    arguments
}

pub struct OnTerminal {
    pane: Arc<Pane>,
    server: Sender<()>,
    permission: PermissionMode,
}

impl OnTerminal {
    pub fn open(terminal: Arc<Terminal>, permission: PermissionMode, reporter: Reporter) -> Self {
        let (server, started) = mpsc::channel();
        let prepare = move |terminal: &Terminal| load_tools(terminal, &started);
        let manners = Manners {
            preparation: Some(Box::new(prepare)),
            // It only puts back what the user has typed during the turn.
            returns_prompts: false,
            ..Manners::default()
        };
        Self {
            pane: Pane::open(terminal, reporter, manners),
            server,
            permission,
        }
    }
}

/// Without this mia's tools would only be there from the second turn on. The list of the servers
/// has them all started when it is opened.
fn load_tools(terminal: &Terminal, started: &Receiver<()>) {
    let Some(hold) = terminal.hold_input() else {
        return;
    };
    let before = terminal.screen().text();
    // The user was faster. Their words must not get mixed up with this.
    if terminal.typed_since(terminal.entered()) || hold.paste("/mcp").is_err() {
        return;
    }
    press_enter(&hold, terminal, &before);
    let _ = started.recv_timeout(PATIENCE);
    // Something moves in the list as long as it waits for a server.
    settle(terminal, None);
    let list = terminal.screen().text();
    hold.press(Key::Escape);
    // What is typed too soon after that would still go to the list.
    settle(terminal, Some(list));
}

/// Waits until nothing moves on the screen, and until it no longer shows `old`.
fn settle(terminal: &Terminal, old: Option<String>) {
    let mut last = None;
    let mut still = 0;
    for _ in 0..40 {
        let now = Some(terminal.screen().text());
        still = if now == last && now != old {
            still + 1
        } else {
            0
        };
        if still == 5 {
            return;
        }
        last = now;
        thread::sleep(Duration::from_millis(50));
    }
}

impl Connection for OnTerminal {
    fn send(&self, input: Input) {
        self.pane.send(input);
    }

    fn interrupt(&self) {
        self.pane.interrupt();
    }

    /// It is answered on the terminal.
    fn answer(&self, _: &InquiryId, _: Response) {}

    /// The user changes them on the terminal.
    fn change(&self, _: Settings) {}

    fn hook(&self, input: HookInput, responder: Responder<HookOutput>) {
        let report: Report = serde_json::from_str(&input.input).unwrap_or_default();
        let answer = match &*input.event {
            SERVER => {
                let _ = self.server.send(());
                HookOutput::default()
            }
            PRE_TOOL_USE => report.verdict(self.permission),
            PRE_INVOCATION if report.is_of_the_agent() => {
                self.pane.tell(Update::NativeId(report.conversation()));
                self.pane.begin();
                hooks::output(&json!({}))
            }
            STOP if report.is_of_the_agent() && report.waits() => {
                self.pane.listen();
                hooks::output(&json!({}))
            }
            _ => hooks::output(&json!({})),
        };
        let _ = responder.send(answer);
    }
}

impl Drop for OnTerminal {
    fn drop(&mut self) {
        self.pane.close();
    }
}
