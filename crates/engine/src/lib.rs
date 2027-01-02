//! The engine: everything mia does, whether a window is open or not.
//!
//! [`Engine::start`] opens what mia knows and goes on with it. From then on the engine is told
//! what the user wants through [`Engine::send`], and whoever wants to see something follows it:
//!
//! ```no_run
//! # use jiff::Timestamp;
//! # use mia_domain::*;
//! # use mia_engine::*;
//! # async fn show(engine: Engine, bot: BotId, session: SessionId) -> Result<(), Refused> {
//! // Everything mia knows, again and again as it changes.
//! let mut workbench = engine.workbench();
//! while let Some(workbench) = workbench.next().await {
//!     println!("{} things need you", workbench.overview(None, Timestamp::now()).needs_you.len());
//! }
//!
//! // One session as it is on the stage. The first news hold the end of its transcript.
//! let mut session = engine.session(session);
//! while let Some(news) = session.next().await {
//!     println!("{} new entries, and now: {:?}", news.events.len(), news.live.writing);
//! }
//!
//! // Nobody has to wait for the answer, but it says why something was not done.
//! let (space, words) = (Space::without_project(bot), "Good morning".into());
//! engine.send(BotCommand::Tell { space, words }).get().await?;
//! # Ok(())
//! # }
//! ```
//!
//! # Inside
//!
//! All state is in `Core` and belongs to one thread. Whatever happens anywhere becomes a task for
//! it: a command, an update from an agent, a call of a tool, the result of slow work. `Core::run`
//! does the tasks that have come together, lets every session do what it can do next, saves all
//! that has changed, and then lets it out into the world. Code on that thread follows three rules:
//!
//! - It changes what mia knows only through the `Ledger`.
//! - It leaves everything outside to `Core::after_saving` or `Core::in_background`.
//! - It sets `Core::stirred` when something may let a session go on.
//!
//! What mia does with one kind of thing is in the module of that name, as methods of `Core`. A new
//! command is a variant in the enum of its area in `mia-domain` and a method there. A new tool is a
//! variant of `mia_bridge::Call` and a method, reached through `tools`.

mod automations;
mod board;
mod bots;
mod chains;
mod core;
mod drafts;
mod engine;
mod github;
mod instructions;
mod items;
mod judging;
mod landing;
mod launch;
mod leading;
mod ledger;
mod mail;
mod memory;
mod messages;
mod missions;
mod pages;
mod pictures;
mod programs;
mod projects;
mod proposals;
mod secrets;
mod sessions;
mod shelf;
mod staff;
mod stopwatch;
mod templates;
mod tools;
mod workers;
mod workflows;
mod worktrees;

pub use core::Clock;
pub use engine::{Engine, StartError, World};
pub use mia_domain::Position;
pub use mia_keyring::{Keyring, MemoryKeyring, SystemKeyring};
pub use mia_news::{Answer, Feed, Follower, News, Page};
pub use mia_store::SpaceFolder;
