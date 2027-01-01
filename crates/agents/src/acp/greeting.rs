//! The talk with an agent before there is a conversation.

use std::{path::Path, process::Command, time::Instant};

use mia_domain::{ModelSpec, PermissionMode};
use serde::Deserialize as _;
use serde_json::{Value, json};

use super::{MODE, Quirks, options::Options, wire::*};
use crate::{
    Leash, Mia, OpenError,
    catalog::{self, CatalogEntry},
    program::{CLIENT, Output, PATIENCE, Program, Said},
};

/// The version of the protocol. A higher number stands for one that is not compatible.
const VERSION: u32 = 1;

/// Asks an agent for one thing after the other.
pub struct Greeting {
    pub program: Program,
    pub output: Output,
    end: Instant,
    /// The number of the last request.
    pub count: u64,
}

impl Greeting {
    /// Starts the command, and lets the agent introduce itself.
    pub fn begin(command: Command, leash: &Leash) -> Result<(Self, AgentCapabilities), OpenError> {
        let (program, output) = Program::start(command, leash)?;
        let mut greeting = Self {
            program,
            output,
            end: Instant::now() + PATIENCE,
            count: 0,
        };
        let introduction = json!({
            "protocolVersion": VERSION,
            "clientInfo": {"name": CLIENT, "version": env!("CARGO_PKG_VERSION")},
            "clientCapabilities": {
                "elicitation": {"form": {}},
                "session": {"configOptions": {"boolean": {}}, "notices": {}, "compaction": {}},
            },
        });
        let answer = greeting.request("initialize", introduction)??;
        let Ok(agent) = Introduction::deserialize(&answer) else {
            return Err(OpenError::Refused("It does not introduce itself.".into()));
        };
        if agent.protocol_version != VERSION {
            let version = agent.protocol_version;
            return Err(OpenError::Refused(format!(
                "It speaks version {version} of the Agent Client Protocol, and Mia version {VERSION}."
            )));
        }
        Ok((greeting, agent.agent_capabilities))
    }

    /// Asks the agent for something, and waits for the answer.
    pub fn request(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, Refusal>, OpenError> {
        self.count += 1;
        self.program.send(&request(self.count, method, &params));
        self.answer()
    }

    /// Asks for a session in which the agent has mia's own server. Nobody overhears what lets it in
    /// there.
    pub fn request_session(
        &mut self,
        method: &str,
        mut params: Value,
        mia: &Mia,
    ) -> Result<Result<Value, Refusal>, OpenError> {
        self.count += 1;
        let shown = request(self.count, method, &params);
        params["mcpServers"] = json!([server(mia)]);
        let message = request(self.count, method, &params);
        self.program.send_secret(&message, &shown);
        self.answer()
    }

    fn answer(&mut self) -> Result<Result<Value, Refusal>, OpenError> {
        loop {
            match self
                .output
                .next_until(self.end)
                .ok_or(OpenError::TimedOut)?
            {
                Said::Line(line) => {
                    let Ok(message) = serde_json::from_str::<Message>(&line) else {
                        continue;
                    };
                    match (message.method, message.id) {
                        (None, Some(id)) if id == self.count => {
                            return Ok(message.error.map_or(Ok(message.result), Err));
                        }
                        (Some(_), Some(id)) => self.program.send(&unsupported(&id)),
                        // An agent that loads a conversation tells all of it once more.
                        _ => {}
                    }
                }
                Said::End(crash) => return Err(OpenError::Crashed(crash.unwrap_or_default())),
            }
        }
    }

    /// Waits until the program is gone.
    fn end(self) {
        drop(self.program);
        while let Said::Line(_) = self.output.next() {}
    }
}

/// mia's own server, for the list of those that the agent is to connect to.
fn server(mia: &Mia) -> Value {
    let variables = mia.access.iter();
    let variables = variables.map(|(name, value)| json!({"name": name, "value": value}));
    json!({
        "name": "mia",
        "command": mia.program,
        "args": ["mcp"],
        "env": variables.collect::<Vec<_>>(),
    })
}

impl From<Refusal> for OpenError {
    fn from(refusal: Refusal) -> Self {
        match refusal.code {
            Refusal::NOT_FOUND => Self::ConversationLost,
            _ => Self::Refused(refusal.words()),
        }
    }
}

/// Starts the command, and asks for the models. Only a session shows them. If the agent cannot
/// delete it, its name comes along, and the user would find it among their own.
pub fn models(
    command: Command,
    folder: &Path,
    quirks: &dyn Quirks,
) -> Result<(Vec<ModelSpec>, Option<String>), OpenError> {
    let (mut greeting, agent) = Greeting::begin(command, &Leash::default())?;
    let new = json!({"cwd": folder, "mcpServers": []});
    let session = greeting.request("session/new", new)??;
    let mut options = Options::new(&session["configOptions"]);
    let default = options.model();
    let hidden = quirks.mode(PermissionMode::Ask).map(|_| MODE);
    let mut models = options.models();
    for model in &mut models {
        // Only the present model shows its options.
        options.choose_model(Some(model.id.clone()));
        let answer = match options.next_change() {
            Some(mut change) => {
                change["sessionId"] = session["sessionId"].clone();
                greeting.request("session/set_config_option", change)?
            }
            None => Ok(Value::Null),
        };
        if let Ok(answer) = answer {
            options.update(&answer["configOptions"]);
            model.options = Some(options.specs(hidden));
        }
    }
    let specs = options.specs(hidden);
    if models.is_empty() && !specs.is_empty() {
        models.push(ModelSpec {
            id: "default".into(),
            name: "Default".into(),
            context_window: None,
            output_limit: None,
            options: Some(specs),
        });
    }
    let models = catalog::normalize_models(
        models.into_iter().map(CatalogEntry::new),
        Some(&default),
        &[],
    );
    let mut left = session["sessionId"].as_str().map(str::to_owned);
    if agent.session_capabilities.delete.is_some() {
        let deletion = json!({"sessionId": left});
        if greeting.request("session/delete", deletion)?.is_ok() {
            left = None;
        }
    }
    greeting.end();
    Ok((models, left))
}
