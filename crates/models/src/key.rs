use std::env;

use mia_keyring::{KeyringError, Secret};

use crate::{CallError, KeySource, Provider};

impl Provider {
    /// Puts a key into the system's keyring, for this provider at its present address. It takes
    /// the place of any key the provider had. If the address changes, there is no key until one
    /// is stored for the new address, so no server is ever sent the key of another.
    ///
    /// The system may ask the user to unlock the keyring, and this waits for it.
    pub fn store_key(&self, key: &str) -> Result<(), CallError> {
        let key = sendable(key)?;
        self.secret()?.store(key).map_err(broken)
    }

    /// Removes the key that was stored for this provider, whatever its address was.
    pub fn delete_key(&self) -> Result<(), CallError> {
        Secret::key(self.id, &self.name).delete().map_err(broken)
    }

    /// Whether there is a key where the settings say, or none is needed.
    pub fn check_key(&self) -> Result<(), CallError> {
        self.find_key().map(drop)
    }

    pub(crate) fn find_key(&self) -> Result<Option<String>, CallError> {
        let key = match &self.key {
            KeySource::None => return Ok(None),
            KeySource::Environment(name) => env::var(name)
                .ok()
                .filter(|key| !key.trim().is_empty())
                .ok_or_else(|| CallError::MissingVariable(name.clone()))?,
            KeySource::Keyring => self.stored_key()?.ok_or(CallError::MissingKey)?,
        };
        sendable(&key).map(|key| Some(key.into()))
    }

    fn stored_key(&self) -> Result<Option<String>, CallError> {
        let key = self.secret()?.find().map_err(broken)?;
        key.map(|key| String::from_utf8(key).map_err(|_| CallError::InvalidKey))
            .transpose()
    }

    fn secret(&self) -> Result<Secret, CallError> {
        Ok(Secret::key(self.id, &self.name).at(self.address()?))
    }
}

fn broken(error: KeyringError) -> CallError {
    CallError::Keyring(error.to_string())
}

/// The key without the space around it that copying often adds.
fn sendable(key: &str) -> Result<&str, CallError> {
    let key = key.trim();
    let is_plain = !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic());
    is_plain.then_some(key).ok_or(CallError::InvalidKey)
}
