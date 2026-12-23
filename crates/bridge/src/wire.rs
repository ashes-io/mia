//! What travels between mia and the programs its agents start: one JSON value per line.

use std::{
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::HookInput;

/// Where a program finds mia and its session's token.
pub const SOCKET: &str = "MIA_SOCKET";
pub const TOKEN: &str = "MIA_TOKEN";

/// The first line of every connection, sent by the program.
#[derive(Serialize, Deserialize)]
pub struct Hello {
    pub token: String,
    pub purpose: Purpose,
}

#[derive(Serialize, Deserialize)]
pub enum Purpose {
    /// Everything that follows is MCP.
    Mcp,
    Hook(HookInput),
    WaitingHook(HookInput),
}

/// mia's answer to a [`Hello`] whose token it knows. Any other is hung up on.
#[derive(Serialize, Deserialize)]
pub struct Welcome;

/// The longest line that is read. Hooks pass on whole files that a tool has read.
const LINE_LIMIT: u64 = 32 << 20;

/// The receiving half of a connection.
pub struct Lines(BufReader<UnixStream>);

impl Lines {
    pub fn new(stream: UnixStream) -> Self {
        Self(BufReader::new(stream))
    }

    /// The next line, or `None` when the connection is over or the line too long.
    pub fn next(&mut self) -> Option<Vec<u8>> {
        let mut line = Vec::new();
        self.0
            .by_ref()
            .take(LINE_LIMIT)
            .read_until(b'\n', &mut line)
            .ok()?;
        line.pop_if(|last| *last == b'\n').map(|_| line)
    }

    pub fn receive<T: DeserializeOwned>(&mut self) -> Option<T> {
        serde_json::from_slice(&self.next()?).ok()
    }

    /// Everything after the lines read so far.
    pub fn into_rest(self) -> BufReader<UnixStream> {
        self.0
    }
}

/// The sending half of a connection.
pub struct Sender {
    stream: UnixStream,
    writing: Mutex<()>,
}

impl Sender {
    pub fn new(stream: UnixStream) -> Self {
        Self {
            stream,
            writing: Mutex::new(()),
        }
    }

    /// Whether the line has reached the other side's socket.
    pub fn send(&self, message: &impl Serialize) -> bool {
        let mut line = serde_json::to_vec(message).expect("only plain data is sent");
        line.push(b'\n');
        let _one_at_a_time = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let sent = (&self.stream).write_all(&line).is_ok();
        if !sent {
            // Part of the line may have gone out, so nothing sensible can follow it.
            self.close();
        }
        sent
    }

    pub fn close(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}
