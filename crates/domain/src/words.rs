use serde::{Deserialize, Serialize};

use crate::{PictureId, WishedMission};

/// What the user says to an agent in one go: a text, pictures, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub text: String,
    /// They are the user's own until this is said, and every session that hears it gets them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<PictureId>,
    /// How to work on it, if the user has chosen that. A bot is told, and proposes such a mission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wish: Option<WishedMission>,
}

impl Words {
    /// Whether there is nothing in it for an agent.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.pictures.is_empty()
    }
}

impl From<String> for Words {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl From<&str> for Words {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
