use std::env;

use mia_domain::ProviderId;
use oo7::{Keyring, zbus::block_on};

use crate::{CallError, KeySource, Provider};

impl Provider {
    /// Puts a key into the system's keyring, for this provider at its present address. It takes
    /// the place of any key the provider had. If the address changes, there is no key until one
    /// is stored for the new address, so no server is ever sent the key of another.
    ///
    /// The system may ask the user to unlock the keyring, and this waits for it.
    pub fn store_key(&self, key: &str) -> Result<(), CallError> {
        let address = self.address()?;
        let key = sendable(key)?;
        let label = format!("mia: {}", self.name);
        block_on(async {
            let keyring = open().await?;
            let attributes = attributes(self.id, address);
            keyring.create_item(&label, &attributes, key, true).await?;
            for item in keyring.search_items(&of_provider(self.id)).await? {
                if item.attributes().await?.get(ADDRESS).map(String::as_str) != Some(address) {
                    item.delete().await?;
                }
            }
            Ok(())
        })
        .map_err(broken)
    }

    /// Removes the key that was stored for this provider, whatever its address was.
    pub fn delete_key(&self) -> Result<(), CallError> {
        block_on(async { open().await?.delete(&of_provider(self.id)).await }).map_err(broken)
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
        let attributes = attributes(self.id, self.address()?);
        let secret = block_on(async {
            let items = open().await?.search_items(&attributes).await?;
            match items.first() {
                Some(item) => item.secret().await.map(Some),
                None => Ok(None),
            }
        });
        let secret = secret.map_err(broken)?;
        secret
            .map(|secret| {
                String::from_utf8(secret.as_bytes().to_vec()).map_err(|_| CallError::InvalidKey)
            })
            .transpose()
    }
}

const ADDRESS: &str = "address";

fn of_provider(provider: ProviderId) -> Vec<(&'static str, String)> {
    vec![
        ("application", "mia".into()),
        ("provider", provider.to_string()),
    ]
}

fn attributes(provider: ProviderId, address: &str) -> Vec<(&'static str, String)> {
    let mut attributes = of_provider(provider);
    attributes.push((ADDRESS, address.into()));
    attributes
}

async fn open() -> oo7::Result<Keyring> {
    let keyring = Keyring::new().await?;
    keyring.unlock().await?;
    Ok(keyring)
}

fn broken(error: oo7::Error) -> CallError {
    use oo7::dbus::Error::{Dismissed, ZBus};
    CallError::Keyring(match error {
        oo7::Error::DBus(Dismissed) => "it is locked and was not unlocked".into(),
        oo7::Error::DBus(ZBus(error)) => error.to_string(),
        error => error.to_string(),
    })
}

/// The key without the space around it that copying often adds.
fn sendable(key: &str) -> Result<&str, CallError> {
    let key = key.trim();
    let is_plain = !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic());
    is_plain.then_some(key).ok_or(CallError::InvalidKey)
}
