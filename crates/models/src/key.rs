use mia_domain::{KeyringError, Secret};

use crate::{CallError, KeySource, Provider};

/// Where a call finds the key of a provider: in the environment or in the keyring.
pub trait Keys: Send + Sync {
    fn variable(&self, name: &str) -> Option<String>;

    fn stored(&self, provider: &Provider, address: &str) -> Result<Option<Secret>, KeyringError>;
}

/// The process's own environment, and no keyring.
pub struct ProcessEnvironment;

impl Keys for ProcessEnvironment {
    fn variable(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn stored(&self, _: &Provider, _: &str) -> Result<Option<Secret>, KeyringError> {
        Ok(None)
    }
}

impl Provider {
    /// The address for which a key in the keyring is valid.
    pub fn key_address(&self) -> Result<&str, CallError> {
        self.address()
    }

    /// Whether there is a key where the settings say, or none is needed.
    pub fn check_key(&self, keys: &dyn Keys) -> Result<(), CallError> {
        self.find_key(keys).map(drop)
    }

    pub(crate) fn find_key(&self, keys: &dyn Keys) -> Result<Option<Secret>, CallError> {
        let key = match &self.key {
            KeySource::None => return Ok(None),
            KeySource::Environment(name) => keys
                .variable(name)
                .filter(|key| !key.trim().is_empty())
                .map(Secret::new)
                .ok_or_else(|| CallError::MissingVariable(name.clone()))?,
            KeySource::Keyring => {
                let address = self.address()?;
                let found = keys
                    .stored(self, address)
                    .map_err(|error| CallError::Keyring(error.0))?;
                found.ok_or(CallError::MissingKey)?
            }
        };
        sendable_key(&key).map(Some)
    }
}

/// The key without the space around it that copying often adds.
pub fn sendable_key(key: &Secret) -> Result<Secret, CallError> {
    let key = key.expose().trim();
    let is_plain = !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic());
    is_plain
        .then(|| Secret::new(key))
        .ok_or(CallError::InvalidKey)
}
