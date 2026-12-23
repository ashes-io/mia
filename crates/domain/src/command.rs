use std::path::PathBuf;

use serde_json::Value;

use crate::{BotId, ItemId, Mode, ProjectId, SessionId};

/// What the user wants mia to do. Looking around is not among it: which session is on screen
/// changes nothing that mia knows.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// The user's decision on an item that needs one: a suggested answer or their own words.
    Answer {
        item: ItemId,
        text: String,
    },
    /// The user speaks to a bot, in its Home.
    Tell {
        bot: BotId,
        text: String,
    },
    PauseBot {
        bot: BotId,
        paused: bool,
    },
    SwitchMode {
        session: SessionId,
        mode: Mode,
    },
    AddProject(PathBuf),
    TrustProject {
        project: ProjectId,
        trusted: bool,
    },
    /// Forgets a project. Its folder stays as it is.
    RemoveProject(ProjectId),
    /// Keeps a named part of the settings.
    Set {
        name: String,
        value: Value,
    },
    /// Tries once more to open mia's data, which could not be used before.
    Retry,
}
