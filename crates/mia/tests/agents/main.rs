//! What running agents can do through `mia mcp` and `mia hook`. Those are the real program;
//! the engine that answers them is played by the tests.
#![cfg(unix)]

mod clients;
#[path = "../codex/mod.rs"]
mod codex;
mod hook;
mod mcp;
mod socket;

use std::{
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use mia_bridge::{Bridge, Request};
use mia_domain::{Role, SessionId, Space};
use tempfile::TempDir;
use uuid::Uuid;

/// Far more than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(60);

type Access = [(&'static str, String); 2];

struct Mia {
    bridge: Bridge,
    requests: Receiver<Request>,
    folder: TempDir,
}

impl Mia {
    fn start() -> Self {
        Self::start_in(tempfile::tempdir().unwrap())
    }

    fn start_in(folder: TempDir) -> Self {
        let (sender, requests) = mpsc::channel();
        let bridge = Bridge::open(&folder.path().join("run"), move |request| {
            let _ = sender.send(request);
        });
        Self {
            bridge: bridge.unwrap(),
            requests,
            folder,
        }
    }

    fn next(&self) -> Request {
        self.requests.recv_timeout(PATIENCE).expect("no request")
    }
}

fn session(n: u128) -> SessionId {
    Uuid::from_u128(n).into()
}

fn space() -> Space {
    Space::without_project(Uuid::from_u128(1).into())
}

fn bot() -> Role {
    Role::Home(space())
}

fn worker() -> Role {
    Role::Worker {
        space: space(),
        item: None,
        parent: None,
    }
}

/// The real program with its three streams piped, as agents start it.
fn program(access: &Access, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mia"));
    command
        .args(arguments)
        .envs(access.clone())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}
