//! Every agent mia can run, through the interface they share. The CLIs are the real ones, their
//! models are played by the mock API, and mia's tools come from the real program.
#![cfg(unix)]
//!
//! A new adapter gets a module here. It describes its CLI as a [`Subject`](bench::Subject) and
//! has [`every_scenario!`] and [`every_scenario_on_a_terminal!`] run against it; what only it can
//! do is tested beside that.

mod antigravity;
mod bench;
mod claude;
mod codex;
mod missions;
mod on_terminal;
mod opencode;
mod pages;
mod pi;
#[path = "../processes/mod.rs"]
mod processes;
mod scenarios;
#[path = "../../../git/tests/common/script.rs"]
mod script;
#[path = "../../../browser/tests/common/site.rs"]
#[allow(dead_code, reason = "each test program uses a part of this")]
mod site;
mod whole;
