//! Keeps what mia knows from one start to the next: everything in one SQLite database, except
//! each bot's identity and memory, which are Markdown files beside it.

mod bot_folder;
mod schema;
mod store;

pub use bot_folder::{BotFile, BotFileError, BotFolder, create_folder};
pub use store::{Change, Error, Page, Position, Store};
