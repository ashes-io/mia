use serde::{Deserialize, Serialize};

use crate::Session;

/// What can be shown beside a session or a mission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Panel {
    /// What the bot of the session has to do, or the items of a mission.
    #[default]
    Items,
    Brief,
    Script,
    Changes,
    /// The texts that the bot keeps.
    Files,
    Browser,
}

impl Panel {
    /// What there is to show about a session, which may be one without a bot.
    pub fn of(session: &Session) -> &'static [Self] {
        match (session.bot(), session.project) {
            (Some(_), _) => &[Self::Items, Self::Changes, Self::Files, Self::Browser],
            (None, Some(_)) => &[Self::Changes, Self::Files, Self::Browser],
            (None, None) => &[Self::Changes, Self::Browser],
        }
    }
}
