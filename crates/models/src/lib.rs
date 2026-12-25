//! The models mia calls itself, and what it uses them for.
//!
//! mia works without any of this: bots think with the user's own agents. But the user can set up
//! a [`Provider`] with its [`Model`]s, and have them do the small text jobs of the [`Helpers`],
//! such as drafting a commit message.
//!
//! # Options
//!
//! Models differ in what they accept, and mia does not know all of it. A [`ModelOption`] is the
//! same description that agents give of their models' options, together with a piece of JSON that
//! says how the value gets into the request. So the user can add an option mia has never heard of.
//!
//! # Keys
//!
//! A key comes from an environment variable or the system's keyring and is looked up for each
//! call. It is never part of a type of this crate, so it cannot be stored, logged or shown by
//! accident. In the keyring it belongs to one address. No call follows a redirect, and what a
//! server says is quoted without the key.
//!
//! # Calls
//!
//! [`Provider::ask`], [`Provider::test`] and [`Provider::list_models`] block, and another thread
//! can stop them through [`Cancel`]. An answer is not streamed: it is short, nobody watches it
//! grow, and half of it is worth nothing. A [`CallError`] names the setting to look at.

mod call;
mod error;
mod helper;
mod http;
mod key;
mod model;
mod presets;
mod protocol;
mod provider;
mod settings;

pub use call::{Completion, Prompt, Request, Usage};
pub use error::{CallError, Field};
pub use helper::{
    AgentRunner, Draft, Fallback, Helper, HelperError, HelperSettings, Helpers, Job, Runner,
};
pub use key::{Keys, ProcessEnvironment, sendable_key};
pub use mia_domain::Cancel;
pub use model::{Capabilities, Model, ModelOption, VALUE};
pub use presets::{Preset, presets};
pub use provider::{KEY, KeySource, Protocol, Provider, Proxy};
pub use settings::Settings;
