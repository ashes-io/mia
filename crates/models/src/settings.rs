use mia_domain::ProviderId;
use serde::{Deserialize, Serialize};

use crate::{HelperSettings, Model, Provider};

/// What the user has set up here, in the form it is stored in: as JSON under [`Settings::NAME`].
/// It holds no key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub providers: Vec<Provider>,
    pub helpers: HelperSettings,
}

impl Settings {
    pub const NAME: &str = "models";

    /// A model and its provider, unless one of them has been removed.
    pub fn model(&self, provider: ProviderId, model: &str) -> Option<(&Provider, &Model)> {
        let provider = self.providers.iter().find(|known| known.id == provider)?;
        let model = provider.models.iter().find(|known| known.id == model)?;
        Some((provider, model))
    }
}
