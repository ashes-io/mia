use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// mia cannot work with its data.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trouble {
    pub cause: DataError,
    /// Where the data is.
    pub folder: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DataError {
    /// Another mia uses it.
    InUse,
    /// A newer mia has written it.
    Newer,
    /// It cannot be understood, for this reason.
    Damaged(String),
    /// It cannot be read or written, for this reason.
    Unreachable(String),
}
