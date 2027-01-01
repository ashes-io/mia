//! Antigravity CLI without its own interface.

use std::{process::Command, sync::Arc};

use mia_bridge::{HookInput, HookOutput, Responder};
use mia_domain::{BuiltIn, InquiryId, PermissionMode, Response, Usage};
use serde_json::{Value, json};

use super::hooks::{self, PRE_INVOCATION, PRE_TOOL_USE, Report, SERVER_TOOL, STOP};
use crate::{
    Connection, Input, OpenError, Settings, Setup, acp,
    acp::{Form, Kind, Status, Tool},
    describe::MIA,
    reporter::Reporter,
};

/// Through this tool the model asks the user something.
const ASK_USER: &str = "ask_question";

pub struct Chat(acp::Chat);

impl Chat {
    pub fn open(command: Command, setup: Setup, reporter: Reporter) -> Result<Self, OpenError> {
        acp::Chat::open(command, setup, Box::new(Quirks), reporter).map(Self)
    }

    pub fn reporter(&self) -> Arc<Reporter> {
        self.0.reporter()
    }
}

impl Connection for Chat {
    fn send(&self, input: Input) {
        self.0.send_if_known(input);
    }

    fn interrupt(&self) {
        self.0.interrupt();
    }

    fn answer(&self, inquiry: &InquiryId, response: Response) {
        self.0.answer(inquiry, response);
    }

    fn change(&self, settings: Settings) {
        self.0.change(settings);
    }

    fn hook(&self, input: HookInput, responder: Responder<HookOutput>) {
        let report: Report = serde_json::from_str(&input.input).unwrap_or_default();
        let answer = match &*input.event {
            PRE_INVOCATION if report.is_of_the_agent() => {
                self.0.take_more(false);
                self.0
                    .hand_over(|waiting| responder.send(hooks::inject(waiting.iter())).is_ok());
                return;
            }
            PRE_TOOL_USE => report.verdict(self.0.permission()),
            STOP if report.is_of_the_agent() => {
                if let Some(reason) = report.failure() {
                    self.0.fail(reason.into());
                }
                self.0.take_more(report.waits());
                hooks::output(&json!({}))
            }
            _ => hooks::output(&json!({})),
        };
        // Antigravity CLI goes on only now, so what it does next comes after this.
        let _ = responder.send(answer);
    }
}

pub struct Quirks;

impl acp::Quirks for Quirks {
    fn mode(&self, permission: PermissionMode) -> Option<&'static str> {
        Some(match permission {
            PermissionMode::AcceptEdits => "accept-edits",
            // It has no mode in which it asks for nothing. mia allows everything instead.
            PermissionMode::Ask | PermissionMode::FullAccess => "default",
        })
    }

    fn built_in(&self) -> &'static [(&'static str, BuiltIn)] {
        &[
            ("model", BuiltIn::Model),
            ("effort", BuiltIn::Model),
            ("new", BuiltIn::NewSession),
            ("clear", BuiltIn::NewSession),
            ("diff", BuiltIn::Changes),
        ]
    }

    fn compacts_by(&self) -> Option<&'static str> {
        Some("compact")
    }

    fn tool(&self, tool: &mut Tool) -> bool {
        let input = tool.raw_input.take().unwrap_or_default();
        match tool.name.as_deref() {
            // The question itself is shown, not that a tool asks it.
            Some(ASK_USER) => return false,
            Some(SERVER_TOOL) => {
                let [server, name] = ["ServerName", "ToolName"].map(|it| input[it].as_str());
                tool.title = server
                    .zip(name)
                    .map(|(server, name)| format!("{server}: {name}"));
                // It counts as the execution of a command otherwise.
                tool.kind = (server == Some(MIA)).then_some(Kind::Mia);
                tool.raw_input = Some(input["Arguments"].clone());
            }
            _ => {
                if let Some(path) = input["Path"].as_str() {
                    tool.title = Some(path.into());
                }
                tool.raw_input = Some(input);
            }
        }
        let output = tool.raw_output.as_ref();
        let code = output.and_then(|output| output["exit_code"].as_i64());
        // A command that has failed is one that has run, by its own count.
        if tool.status == Some(Status::Completed) && code.is_some_and(|code| code != 0) {
            tool.status = Some(Status::Failed);
        }
        true
    }

    /// There are always the same words around the questions. Beside each there is a second field
    /// for an answer in the user's own words.
    fn form(&self, form: &mut Form) {
        form.message.clear();
        form.fields.retain(|field| !field.name.ends_with("_other"));
        for field in &mut form.fields {
            field.own_words = Some(format!("{}_other", field.name));
        }
    }

    fn usage(&self, result: &Value) -> Option<Usage> {
        let usage = &result["usage"];
        let count = |name: &str| usage[name].as_u64();
        Some(Usage {
            input: count("inputTokens")? + count("cachedWriteTokens").unwrap_or_default(),
            cached: count("cachedReadTokens")?,
            output: count("outputTokens")?,
        })
    }
}
