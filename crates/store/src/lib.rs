//! Keeps what mia knows from one start to the next: everything in one SQLite database, except
//! each bot's identity and memory, which are Markdown files beside it, and the user's own pictures.

mod bot_folder;
mod pictures;
mod schema;
mod store;

pub use bot_folder::{BotFileError, BotFolder, create_folder};
pub use pictures::picture_file;
pub use store::{Change, Error, Page, Position, Store};
