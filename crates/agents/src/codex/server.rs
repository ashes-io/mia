//! `codex app-server`, which speaks JSON-RPC: in lines over its standard input and output, or on a
//! socket that it shares with others.

#[cfg(windows)]
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    socket::{self, Socket},
    wire::Message,
};
use crate::{
    Leash, OpenError,
    program::{Output, PATIENCE, Program, Said},
};

/// How long to wait before trying again to reach it.
const MOMENT: Duration = Duration::from_millis(10);

pub struct Server {
    pub client: Client,
    pub output: Output,
    /// What the server said beside its answers.
    pub news: Vec<Message>,
}

/// The way to talk to the server. Dropping it ends the server.
pub struct Client {
    program: Program,
    /// `None` if it listens to its standard input.
    socket: Option<Socket>,
}

impl Client {
    pub fn send(&self, message: &Value) {
        match &self.socket {
            Some(socket) => {
                self.program.is_told(message);
                socket.send(message);
            }
            None => self.program.send(message),
        }
    }

    /// Ends the server.
    pub fn end(&self) {
        self.program.end();
    }
}

impl Server {
    /// Starts a server for mia alone.
    pub fn start(mut command: Command, version: &str, leash: &Leash) -> Result<Self, OpenError> {
        command.arg("app-server");
        let (program, output) = Program::start(command, leash)?;
        let socket = None;
        Self::greet(Client { program, socket }, output, version)
    }

    /// Starts a server on this socket, where others can talk to it as well.
    #[cfg(unix)]
    pub fn listen(
        mut command: Command,
        socket: &Path,
        version: &str,
        leash: &Leash,
    ) -> Result<Self, OpenError> {
        command.args(["app-server", "--listen", &address(socket)]);
        let (program, output) = Program::start(command, leash)?;
        let end = Instant::now() + PATIENCE;
        let stream = loop {
            // Codex makes a link here, because the real path has to be short.
            if let Ok(stream) = fs::canonicalize(socket).and_then(UnixStream::connect) {
                break stream;
            }
            if let Some(Said::End(crash)) = output.next_until(Instant::now() + MOMENT) {
                return Err(OpenError::Crashed(crash.unwrap_or_default()));
            }
            if Instant::now() > end {
                return Err(OpenError::TimedOut);
            }
        };
        let (socket, messages) = socket::greet(stream)?;
        let socket = Some(socket);
        Self::greet(
            Client { program, socket },
            output.instead(messages),
            version,
        )
    }

    #[cfg(windows)]
    pub fn listen(
        mut command: Command,
        socket: &Path,
        version: &str,
        leash: &Leash,
    ) -> Result<Self, OpenError> {
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let ws = format!("ws://127.0.0.1:{port}");
        if let Some(parent) = socket.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(socket, &ws)?;
        command.args(["app-server", "--listen", &ws]);
        let (program, output) = Program::start(command, leash)?;
        let end = Instant::now() + PATIENCE;
        let stream = loop {
            if let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) {
                let _ = stream.set_nodelay(true);
                break stream;
            }
            if let Some(Said::End(crash)) = output.next_until(Instant::now() + MOMENT) {
                return Err(OpenError::Crashed(crash.unwrap_or_default()));
            }
            if Instant::now() > end {
                return Err(OpenError::TimedOut);
            }
        };
        let (socket, messages) = socket::greet(stream)?;
        let socket = Some(socket);
        Self::greet(
            Client { program, socket },
            output.instead(messages),
            version,
        )
    }

    /// Introduces the client to the server.
    fn greet(client: Client, output: Output, version: &str) -> Result<Self, OpenError> {
        let mut server = Self {
            client,
            output,
            news: Vec::new(),
        };
        // Codex derives its HTTP originator and User-Agent from clientInfo, so keep its own identity.
        let info = json!({"name": "codex_cli_rs", "title": "Codex", "version": version});
        server.ask(
            "initialize",
            json!({"clientInfo": info, "capabilities": {"experimentalApi": true}}),
        )?;
        server.client.send(&json!({"method": "initialized"}));
        Ok(server)
    }

    /// Asks for something and waits for the answer.
    pub fn ask(&mut self, method: &str, params: Value) -> Result<Value, OpenError> {
        let request = request(method, params);
        self.client.send(&request);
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

/// How Codex names a socket.
#[cfg(unix)]
pub fn address(socket: &Path) -> String {
    format!("unix://{}", socket.display())
}

#[cfg(windows)]
pub fn address(socket: &Path) -> String {
    fs::read_to_string(socket).unwrap_or_default()
}

pub fn request(method: &str, params: Value) -> Value {
    json!({"id": Uuid::new_v4(), "method": method, "params": params})
}
