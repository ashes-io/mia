//! Small text jobs that Mia runs through the user's configured agent.
//!
//! Each [`Helper`] carries an English prompt template and turns the agent's reply into a
//! [`Draft`], such as a commit message or pull request title and description. When the agent
//! fails or returns nothing, [`Helpers`] falls back to a plain rule and pauses retries for that
//! helper with exponential backoff until the pause expires or [`Helpers::resume`] clears it.

mod helper;

pub use helper::{AgentRunner, Draft, Fallback, Helper, HelperError, Helpers, Job};
pub use mia_domain::Cancel;
