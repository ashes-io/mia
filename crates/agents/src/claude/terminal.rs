//! Claude Code with its own interface. What it is doing it declares to the terminal; which
//! conversation it is in, and what the user has changed there, it tells its hooks.

use std::{
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{InquiryId, PermissionMode, Response, Update};
use mia_terminal::Terminal;
use serde::Deserialize;
use serde_json::{Value, json};

use super::permission;
use crate::{
    Connection, Input, Settings,
    reporter::Reporter,
    terminal::{Manners, Pane},
};

const SESSION_START: &str = "SessionStart";
const PROMPT: &str = "UserPromptSubmit";
const STOP: &str = "Stop";
const SESSION_END: &str = "SessionEnd";
/// Not an event of Claude Code's: the hook that waits for mail.
const MAIL: &str = "Mail";

/// The hooks through which Claude Code reaches mia, in the form that its settings have.
pub fn hooks(mia: &Path) -> Value {
    let reports =
        |event| json!({"type": "command", "command": mia, "args": ["hook", event], "timeout": 5});
    // It stays in the background, and wakes the agent with what it writes to its standard error.
    let waits = json!({
        "type": "command",
        "command": mia,
        "args": ["hook", "--wait", MAIL],
        "asyncRewake": true,
        "timeout": 2_000_000,
        // What the user sees of it, and what the model reads before the text. Without them both
        // are told that a hook has failed.
        "rewakeSummary": "Message from Mia",
        "rewakeMessage": "Message from Mia:",
    });
    // Mail that is delivered counts as a prompt, so there is always a hook that waits.
    json!({
        SESSION_START: [{"hooks": [reports(SESSION_START), waits]}],
        PROMPT: [{"hooks": [reports(PROMPT), waits]}],
        STOP: [{"hooks": [reports(STOP)]}],
        SESSION_END: [{"hooks": [reports(SESSION_END)]}],
    })
}

/// What a hook is told.
#[derive(Deserialize)]
struct Report {
    session_id: String,
    permission_mode: Option<String>,
    /// How a conversation began.
    source: Option<String>,
    /// How it ended.
    reason: Option<String>,
    /// What still runs when a turn is over.
    #[serde(default)]
    background_tasks: Vec<Value>,
}

pub struct OnTerminal {
    pane: Arc<Pane>,
    mail: Arc<Mutex<Option<Responder<HookOutput>>>>,
    permission: Mutex<PermissionMode>,
}

impl OnTerminal {
    pub fn open(terminal: Arc<Terminal>, permission: PermissionMode, reporter: Reporter) -> Self {
        let mail = Arc::<Mutex<Option<Responder<HookOutput>>>>::default();
        let waiting = mail.clone();
        let give = move |text: &str| {
            let waiting = waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            let output = HookOutput {
                stderr: text.into(),
                code: 2,
                ..HookOutput::default()
            };
            waiting.is_some_and(|hook| hook.send(output).is_ok())
        };
        let manners = Manners {
            mail: Some(Box::new(give)),
            ..Manners::default()
        };
        Self {
            pane: Pane::open(terminal, reporter, manners),
            mail,
            permission: Mutex::new(permission),
        }
    }

    fn report(&self, event: &str, report: Report) {
        if let Some(mode) = &report.permission_mode {
            let mode = permission(mode);
            let mut known = self
                .permission
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if *known != mode {
                *known = mode;
                self.pane.tell(Update::Permission(mode));
            }
        }
        // A conversation that has just started cannot be resumed before something is said in it.
        // One that the user began or chose inside can.
        if report.source.as_deref() != Some("startup") && event != SESSION_END {
            self.pane.tell(Update::NativeId(report.session_id));
        }
        match event {
            PROMPT => self.pane.begin(),
            STOP if !report.background_tasks.is_empty() => self.pane.rest_silently(),
            SESSION_END if matches!(report.reason.as_deref(), Some("clear" | "resume")) => {
                self.pane.turn_away();
            }
            _ => {}
        }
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
        if input.event == MAIL {
            *self.mail.lock().unwrap_or_else(PoisonError::into_inner) = Some(responder);
            self.pane.deliver();
        } else {
            if let Ok(report) = serde_json::from_str(&input.input) {
                self.report(&input.event, report);
            }
            // Claude Code goes on only now, so what it does next comes after this.
            let _ = responder.send(HookOutput::default());
        }
    }
}

impl Drop for OnTerminal {
    fn drop(&mut self) {
        self.pane.close();
    }
}
