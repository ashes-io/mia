//! Keeps what mia knows from one start to the next: everything in one SQLite database, except
//! the identity and the memories of each bot, which are Markdown files beside it, and pictures.

mod pictures;
mod schema;
mod space_folder;
mod store;

pub use pictures::{find_picture, keep_picture, share_pictures};
pub use space_folder::{BotFileError, ProjectFolder, SpaceFolder, create_folder};
pub use store::{Change, Error, Page, Position, Store};
