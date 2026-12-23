//! Secrets the user has given to mia. They are in the system's keyring and nowhere else.

use mia_domain::{AgentId, ProviderId};
use oo7::{Keyring, zbus::block_on};

/// Why the keyring could not be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct KeyringError(String);

/// The place of one secret in the keyring.
///
/// The system may ask the user to unlock the keyring. Whatever is done here waits for that, so it
/// belongs on a thread of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Secret {
    /// What the system calls it.
    label: String,
    /// Whose it is. Nobody has more than one.
    owner: Attributes,
    /// What else has to be right for it to be found.
    condition: Attributes,
}

type Attributes = Vec<(&'static str, String)>;

impl Secret {
    /// The key of a provider of this name.
    pub fn key(provider: ProviderId, name: &str) -> Self {
        Self {
            label: format!("mia: {name}"),
            owner: of_mia([("provider", provider.to_string())]),
            condition: Vec::new(),
        }
    }

    /// The same, but only for this address. It is not found for any other, so no server is ever
    /// sent the key of another.
    pub fn at(mut self, address: &str) -> Self {
        self.condition.push(("address", address.into()));
        self
    }

    /// The value of an environment variable for an agent.
    pub fn variable(agent: &AgentId, name: &str) -> Self {
        Self {
            label: format!("mia: {name} for {}", agent.0),
            owner: of_mia([("agent", agent.0.clone()), ("variable", name.into())]),
            condition: Vec::new(),
        }
    }

    /// Puts the secret into the keyring, in the place of any other that its owner had.
    pub fn store(&self, secret: &str) -> Result<(), KeyringError> {
        let all = self.attributes();
        block_on(async {
            let keyring = open().await?;
            keyring.create_item(&self.label, &all, secret, true).await?;
            for item in keyring.search_items(&self.owner).await? {
                let known = item.attributes().await?;
                let is_new = |(name, value): &(&str, String)| known.get(*name) == Some(value);
                if !self.condition.iter().all(is_new) {
                    item.delete().await?;
                }
            }
            Ok(())
        })
        .map_err(broken)
    }

    /// `None` if there is no such secret.
    pub fn find(&self) -> Result<Option<Vec<u8>>, KeyringError> {
        let all = self.attributes();
        let secret = block_on(async {
            let items = open().await?.search_items(&all).await?;
            match items.first() {
                Some(item) => item.secret().await.map(Some),
                None => Ok(None),
            }
        });
        Ok(secret.map_err(broken)?.map(|it| it.as_bytes().to_vec()))
    }

    /// Removes whatever secret its owner has.
    pub fn delete(&self) -> Result<(), KeyringError> {
        block_on(async { open().await?.delete(&self.owner).await }).map_err(broken)
    }

    fn attributes(&self) -> Attributes {
        [self.owner.clone(), self.condition.clone()].concat()
    }
}

fn of_mia<const N: usize>(owner: [(&'static str, String); N]) -> Attributes {
    [("application", "mia".into())]
        .into_iter()
        .chain(owner)
        .collect()
}

async fn open() -> oo7::Result<Keyring> {
    let keyring = Keyring::new().await?;
    keyring.unlock().await?;
    Ok(keyring)
}

fn broken(error: oo7::Error) -> KeyringError {
    use oo7::dbus::Error::{Dismissed, ZBus};
    KeyringError(match error {
        oo7::Error::DBus(Dismissed) => "it is locked and was not unlocked".into(),
        oo7::Error::DBus(ZBus(error)) => error.to_string(),
        error => error.to_string(),
    })
}
