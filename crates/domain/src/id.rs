use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl From<Uuid> for $name {
            fn from(id: Uuid) -> Self {
                Self(id)
            }
        }

        impl From<$name> for Uuid {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    )*};
}

ids! {
    AutomationId,
    BotId,
    /// Everything that follows from one word of the user or one automation run.
    ChainId,
    /// A paired computer that may open windows of this service.
    DeviceId,
    /// A duty that the user has added.
    DutyId,
    /// Something given to an agent to work on.
    InputId,
    ItemId,
    MemoryId,
    MissionId,
    /// A picture of the user's own that mia keeps. What it shows never changes.
    PictureId,
    ProjectId,
    /// An AI API that mia itself can call.
    ProviderId,
    SessionId,
    TeamId,
}
