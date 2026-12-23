//! `codex app-server`, which speaks JSON-RPC in lines.

use std::{
    process::Command,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use uuid::Uuid;

use super::wire::Message;
use crate::{
    OpenError,
    program::{Output, Program, Said},
};

/// How long the server may take to answer while it is being set up.
const PATIENCE: Duration = Duration::from_secs(60);

pub struct Server {
    pub program: Program,
    pub output: Output,
    /// What the server said beside its answers.
    pub news: Vec<Message>,
}

impl Server {
    /// Starts the server and introduces mia to it.
    pub fn start(mut command: Command) -> Result<Self, OpenError> {
        command.arg("app-server");
        let (program, output) = Program::start(command)?;
        let mut server = Self {
            program,
            output,
            news: Vec::new(),
        };
        let mia = json!({"name": "mia", "title": "mia", "version": env!("CARGO_PKG_VERSION")});
        server.ask(
            "initialize",
            json!({"clientInfo": mia, "capabilities": {"experimentalApi": true}}),
        )?;
        server.program.send(&json!({"method": "initialized"}));
        Ok(server)
    }

    /// Asks for something and waits for the answer.
    pub fn ask(&mut self, method: &str, params: Value) -> Result<Value, OpenError> {
        let request = request(method, params);
        self.program.send(&request);
        let end = Instant::now() + PATIENCE;
        loop {
            let said = self.output.next_until(end).ok_or(OpenError::TimedOut)?;
            let line = match said {
                Said::Line(line) => line,
                Said::End(crash) => return Err(OpenError::Crashed(crash.unwrap_or_default())),
            };
            match serde_json::from_str(&line) {
                Ok(Message::Answer { id, result }) if id == request["id"] => {
                    return result.map_err(|error| OpenError::Refused(error.message));
                }
                Ok(message) => self.news.push(message),
                // It says nothing that mia knows.
                Err(_) => {}
            }
        }
    }
}

pub fn request(method: &str, params: Value) -> Value {
    json!({"id": Uuid::new_v4(), "method": method, "params": params})
}
