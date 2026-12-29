//! The program as people start, close and quit it, on a desktop of its own.
#![cfg(unix)]

mod breaking;
mod calling;
#[path = "../codex/mod.rs"]
mod codex;
mod debugging;
mod desktop;
mod ending;
mod environment;
mod failing;
mod login;
mod missions;
mod notices;
mod panes;
mod remote;
#[path = "../../../git/tests/common/script.rs"]
mod script;
mod starting;
mod terminal;
mod tools;
mod tray;
mod wayland;
mod work;
