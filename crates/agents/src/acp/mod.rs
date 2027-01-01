//! Any agent that speaks the Agent Client Protocol, version 1: JSON-RPC in lines on its standard
//! input and output.
//!
//! An adapter brings the command that starts its agent, and [`Quirks`] for what the protocol does
//! not say.
//!
//! mia tells the agent only what it is good at itself: forms, switches, notices and compactions
//! are shown. Files and terminals stay with the agent, which reads, writes and runs by itself what
//! it otherwise would ask mia to.

mod chat;
mod form;
mod greeting;
mod options;
mod tools;
mod wire;

use mia_domain::{BuiltIn, PermissionMode, Usage};
use serde_json::Value;

pub use chat::Chat;
pub use form::Form;
pub use greeting::models;
pub use wire::{Kind, Status, Tool};

/// What sets one agent apart from the others. The defaults suit an agent of which nothing else is
/// known than that it speaks the protocol.
pub trait Quirks: Send + Sync {
    /// The value for this mode of its option [`MODE`]. mia uses that option for nothing else then,
    /// and the user does not see it.
    fn mode(&self, _: PermissionMode) -> Option<&'static str> {
        None
    }

    /// Puts what a tool does into better words. False if the user need not know about it.
    fn tool(&self, _: &mut Tool) -> bool {
        true
    }

    /// What only the agent's own interface does behind a slash, and mia too.
    fn built_in(&self) -> &'static [(&'static str, BuiltIn)] {
        &[]
    }

    /// The command by which the user has the conversation compacted, if the agent does not say
    /// that this is done.
    fn compacts_by(&self) -> Option<&'static str> {
        None
    }

    /// Puts into a better form what the agent asks.
    fn form(&self, _: &mut Form) {}

    /// What a turn has used, by what the agent says at its end.
    fn usage(&self, _: &Value) -> Option<Usage> {
        None
    }
}

/// The option that says how freely an agent works, by the convention of the protocol.
const MODE: &str = "mode";
