use serde::{Deserialize, Serialize};

use crate::PictureId;

/// How the user appears in mia.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserSettings {
    /// `None` until they have said it.
    pub name: Option<String>,
    pub picture: Option<PictureId>,
}

impl UserSettings {
    /// The part of the settings that holds this.
    pub const NAME: &str = "user";
}
