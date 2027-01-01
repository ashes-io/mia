//! The coding agents that mia can run, each behind the same interface.
//!
//! [`agents`] lists those that mia knows, and [`custom`] makes one of any command. An [`Agent`] is
//! found on the user's machine with [`Cli::find`] and started with [`Agent::open`], in mia's own
//! view or in a terminal. What it does arrives as [`Update`](mia_domain::Update)s, and what it is
//! to do goes through its [`Connection`]:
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
//!
//! For an agent that speaks the Agent Client Protocol, `acp` does all of this. Its adapter is a
//! profile, a command, and `acp::Quirks` for what the protocol leaves open.
//!
//! # On a terminal
//!
//! There the agent shows its own interface and keeps its own transcript. An adapter tells mia only
//! what it needs to know beside that:
//!
//! - every `Signal`, from what the agent declares: hooks, a protocol, or OSC 7501;
//! - the `NativeId`, also when the user goes to another conversation there;
//! - what was `Taken` of the input;
//! - `Asking` and `Withdrawn`, so that the user learns what the agent wants without looking there.
//!   The subject is `Elsewhere`, unless the agent takes the answer from mia as well;
//! - the `Permission`, when the user changes it there;
//! - the `Context`, and the usage with an `Entry::Ended`, if the agent declares them.
//!
//! A `Reporter` leaves out the rest, so an adapter may tell more. An agent whose interface shares a
//! server with mia is followed and spoken to through that server, much as in mia's own view.
//! `Pane` does all of it for agents that use OSC 7501, and gives them their input without
//! disturbing the user:
//!
//! - Nothing is given to an agent before it rests. What came during a turn that the user stopped
//!   is dropped, so that nothing starts right after it.
//! - Work that ends without being declared done or failed was stopped by the user.
//! - The user's words are typed, and wait while the user may have something half-typed. Any other
//!   input has to reach the agent by a way that leaves the keyboard alone, and is marked as not
//!   being the user's.
//!
//! An agent that starts in a new folder or for the first time may ask something before it is ready.
//! What the user has decided in mia already, an adapter passes on where the agent takes it for this
//! session alone: that they trust the folder, for example. The user's own settings stay as they
//! are, so whatever the agent asks all the same is for the user to answer.

mod acp;
mod agent;
mod antigravity;
mod catalog;
mod claude;
mod cli;
mod codex;
mod complaint;
mod custom;
mod describe;
mod opencode;
mod pi;
mod program;
mod reporter;
mod shell;
mod tap;
mod terminal;

use mia_domain::CustomAgent;

pub use agent::{
    Agent, Author, Connection, Input, Leash, Mia, OpenError, Settings, Setup, Updates, View,
};
pub use cli::{Cli, CliError};
pub use tap::{Overheard, Speaker, Tap};

/// Every agent mia has an adapter for.
pub fn agents() -> Vec<Box<dyn Agent>> {
    vec![
        Box::new(claude::Claude),
        Box::new(codex::Codex),
        Box::new(pi::Pi),
        Box::new(antigravity::Antigravity),
        Box::new(opencode::OpenCode),
    ]
}

/// An agent that the user has added. For Chat it is reached over the Agent Client Protocol. On a
/// terminal its state stays unknown unless the program declares it with OSC 7501, and until it
/// does so for the first time, nothing that is sent to it is typed.
pub fn custom(agent: CustomAgent) -> Box<dyn Agent> {
    Box::new(agent)
}
