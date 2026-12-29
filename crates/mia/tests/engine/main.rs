//! Full runs: the engine with a real agent, whose model is played by the mock API and which
//! finds mia's tools through the real program.
#![cfg(unix)]

mod automations;
mod bench;
mod judging;
mod leading;
mod messages;
mod missions;
#[path = "../processes/mod.rs"]
mod processes;
mod proving;
mod sessions;
mod spaces;
mod workers;
