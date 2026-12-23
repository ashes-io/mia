//! The coding agents that mia can run, each behind the same interface.
//!
//! [`agents`] lists them. An [`Agent`] is found on the user's machine with [`Cli::find`] and
//! started with [`Agent::open`], in mia's own view or in a terminal. What it does arrives as
//! [`Update`](mia_domain::Update)s, and what it is to do goes through its [`Connection`]:
//!
//! ```no_run
//! # use mia_agents::*;
//! # fn start(setup: Setup, words: Input) -> Result<(), Box<dyn std::error::Error>> {
//! for agent in agents() {
//!     let profile = agent.profile();
//!     let cli = Cli::find(&profile, None, Vec::new())?;
//!     let updates = Box::new(|update| println!("{update:?}"));
//!     let connection = agent.open(&cli, setup.clone(), View::Chat, updates)?;
//!     connection.send(words.clone());
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # Adding an agent
//!
//! Write a module that implements [`Agent`] and [`Connection`], and add it to [`agents`]. Nothing
//! else in mia changes. A `Reporter` stands between every adapter and the rest: tell it what the
//! agent said, and it sees to the rules that updates follow. `Program` runs a CLI that speaks in
//! lines, and `describe` puts tools into words.

mod agent;
mod claude;
mod cli;
mod codex;
mod describe;
mod program;
mod reporter;

pub use agent::{
    Agent, Author, Capabilities, Connection, Input, Mia, OpenError, Profile, Settings, Setup,
    Updates, View,
};
pub use cli::{Cli, CliError, Version};

/// Every agent mia has an adapter for.
pub fn agents() -> Vec<Box<dyn Agent>> {
    vec![Box::new(claude::Claude), Box::new(codex::Codex)]
}
