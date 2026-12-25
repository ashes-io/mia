//! Secrets the user has given to mia. They are in the system's keyring and nowhere else.

use std::sync::{Mutex, MutexGuard, PoisonError};

use mia_domain::{AgentId, DeviceId, ProviderId};
pub use mia_domain::{KeyringError, Secret};
use oo7::zbus::block_on;

/// Where secrets are kept, such as the system's keyring or a stand-in in a test.
///
/// The system may ask the user to unlock the keyring. Whatever is done here waits for that, so it
/// belongs on a thread of its own.
pub trait Keyring: Send + Sync {
    /// Puts the secret into the keyring, in the place of any other that its owner had.
    fn store(&self, place: &Place, secret: &Secret) -> Result<(), KeyringError>;

    /// `None` if there is no such secret.
    fn find(&self, place: &Place) -> Result<Option<Secret>, KeyringError>;

    /// Removes whatever secret its owner has.
    fn delete(&self, place: &Place) -> Result<(), KeyringError>;
}

/// The place of one secret in the keyring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// What the system calls it.
    label: String,
    /// Whose it is. Nobody has more than one.
    owner: Attributes,
    /// What else has to be right for it to be found.
    condition: Attributes,
}

type Attributes = Vec<(&'static str, String)>;

impl Place {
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

    /// The private key by which this computer proves itself to another computer's service.
    pub fn device_key(device: DeviceId, service_name: &str) -> Self {
        Self {
            label: format!("mia: device key for {service_name}"),
            owner: of_mia([("device", device.to_string())]),
            condition: Vec::new(),
        }
    }

    fn attributes(&self) -> Attributes {
        [self.owner.clone(), self.condition.clone()].concat()
    }
}

/// The keyring of the user's desktop.
pub struct SystemKeyring;

impl Keyring for SystemKeyring {
    fn store(&self, place: &Place, secret: &Secret) -> Result<(), KeyringError> {
        let all = place.attributes();
        block_on(async {
            let keyring = open().await?;
            keyring
                .create_item(&place.label, &all, secret.expose(), true)
                .await?;
            for item in keyring.search_items(&place.owner).await? {
                let known = item.attributes().await?;
                let is_new = |(name, value): &(&str, String)| known.get(*name) == Some(value);
                if !place.condition.iter().all(is_new) {
                    item.delete().await?;
                }
            }
            Ok(())
        })
        .map_err(broken)
    }

    fn find(&self, place: &Place) -> Result<Option<Secret>, KeyringError> {
        let all = place.attributes();
        let secret = block_on(async {
            let items = open().await?.search_items(&all).await?;
            match items.first() {
                Some(item) => item.secret().await.map(Some),
                None => Ok(None),
            }
        });
        let found = secret.map_err(broken)?;
        Ok(found.and_then(|it| {
            String::from_utf8(it.as_bytes().to_vec())
                .ok()
                .map(Secret::new)
        }))
    }

    fn delete(&self, place: &Place) -> Result<(), KeyringError> {
        block_on(async { open().await?.delete(&place.owner).await }).map_err(broken)
    }
}

/// A stand-in keyring in memory, which can also be locked or absent.
#[derive(Default)]
pub struct MemoryKeyring(Mutex<Memory>);

#[derive(Default)]
struct Memory {
    state: State,
    items: Vec<(Attributes, String)>,
}

#[derive(Default)]
enum State {
    #[default]
    Available,
    Locked,
    Missing,
}

impl MemoryKeyring {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn unlock(&self) {
        self.lock_inner().state = State::Available;
    }

    pub fn lock(&self) {
        self.lock_inner().state = State::Locked;
    }

    pub fn remove(&self) {
        self.lock_inner().state = State::Missing;
    }

    fn lock_inner(&self) -> MutexGuard<'_, Memory> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Keyring for MemoryKeyring {
    fn store(&self, place: &Place, secret: &Secret) -> Result<(), KeyringError> {
        let mut memory = self.lock_inner();
        memory.check()?;
        memory
            .items
            .retain(|(known, _)| !has_all(known, &place.owner));
        memory
            .items
            .push((place.attributes(), secret.expose().to_owned()));
        Ok(())
    }

    fn find(&self, place: &Place) -> Result<Option<Secret>, KeyringError> {
        let memory = self.lock_inner();
        memory.check()?;
        let wanted = place.attributes();
        let found = memory
            .items
            .iter()
            .find(|(known, _)| has_all(known, &wanted));
        Ok(found.map(|(_, value)| Secret::new(value.clone())))
    }

    fn delete(&self, place: &Place) -> Result<(), KeyringError> {
        let mut memory = self.lock_inner();
        memory.check()?;
        memory
            .items
            .retain(|(known, _)| !has_all(known, &place.owner));
        Ok(())
    }
}

impl Memory {
    fn check(&self) -> Result<(), KeyringError> {
        match self.state {
            State::Available => Ok(()),
            State::Locked => Err(KeyringError("it is locked and was not unlocked".into())),
            State::Missing => Err(KeyringError(
                "org.freedesktop.secrets was not provided by any .service files".into(),
            )),
        }
    }
}

fn has_all(known: &Attributes, wanted: &Attributes) -> bool {
    wanted.iter().all(|pair| known.contains(pair))
}

fn of_mia<const N: usize>(owner: [(&'static str, String); N]) -> Attributes {
    [("application", "mia".into())]
        .into_iter()
        .chain(owner)
        .collect()
}

async fn open() -> oo7::Result<oo7::Keyring> {
    let keyring = oo7::Keyring::new().await?;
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
