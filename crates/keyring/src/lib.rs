//! Secrets the user has given to mia. They are in the system's keyring and nowhere else.

use std::sync::{Mutex, MutexGuard, PoisonError};

use mia_domain::{AgentId, DeviceId, ProviderId};
pub use mia_domain::{KeyringError, Secret};
#[cfg(target_os = "linux")]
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
            label: format!("Mia: {name}"),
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
            label: format!("Mia: {name} for {}", agent.0),
            owner: of_mia([("agent", agent.0.clone()), ("variable", name.into())]),
            condition: Vec::new(),
        }
    }

    /// The private key by which this computer proves itself to another computer's service.
    pub fn device_key(device: DeviceId, service_name: &str) -> Self {
        Self {
            label: format!("Mia: device key for {service_name}"),
            owner: of_mia([("device", device.to_string())]),
            condition: Vec::new(),
        }
    }

    fn attributes(&self) -> Attributes {
        [self.owner.clone(), self.condition.clone()].concat()
    }
}

/// The keyring of the user's desktop. On other systems a program brings a [`Keyring`] of its own.
#[cfg(any(target_os = "linux", windows))]
pub struct SystemKeyring;

#[cfg(target_os = "linux")]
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

#[cfg(windows)]
impl Keyring for SystemKeyring {
    fn store(&self, place: &Place, secret: &Secret) -> Result<(), KeyringError> {
        use std::{io, ptr};
        use windows_sys::Win32::{
            Foundation::FILETIME,
            Security::Credentials::{
                CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
            },
        };

        let mut target = wide_null(&credential_payload::target_name(place));
        let mut comment = wide_null(&place.label);
        let mut blob = credential_payload::encode(place, secret)?;
        let blob_size = u32::try_from(blob.len())
            .map_err(|_| KeyringError("the secret is too large for the keyring".into()))?;
        let credential = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            Comment: comment.as_mut_ptr(),
            LastWritten: FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            CredentialBlobSize: blob_size,
            CredentialBlob: if blob.is_empty() {
                ptr::null_mut()
            } else {
                blob.as_mut_ptr()
            },
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: ptr::null_mut(),
            TargetAlias: ptr::null_mut(),
            UserName: ptr::null_mut(),
        };
        #[expect(unsafe_code, reason = "Win32 Credential Manager is an FFI interface")]
        // SAFETY: `target`, `comment` and `blob` outlive `CredWriteW`; the wide strings end in
        // NUL and `blob` holds `blob_size` bytes.
        let ok = unsafe { CredWriteW(&credential, 0) };
        if ok == 0 {
            return Err(KeyringError(io::Error::last_os_error().to_string()));
        }
        Ok(())
    }

    fn find(&self, place: &Place) -> Result<Option<Secret>, KeyringError> {
        use std::{io, ptr, slice};
        use windows_sys::Win32::{
            Foundation::ERROR_NOT_FOUND,
            Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW},
        };

        let target = wide_null(&credential_payload::target_name(place));
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        #[expect(unsafe_code, reason = "Win32 Credential Manager is an FFI interface")]
        // SAFETY: `target` is a NUL-terminated UTF-16 string and `credential` receives the
        // system-allocated pointer on success.
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == i32::try_from(ERROR_NOT_FOUND).ok() {
                return Ok(None);
            }
            return Err(KeyringError(error.to_string()));
        }
        #[expect(unsafe_code, reason = "Win32 Credential Manager is an FFI interface")]
        // SAFETY: `CredReadW` succeeded, so `credential` points to a valid `CREDENTIALW` until
        // `CredFree` releases it below.
        let bytes = unsafe {
            let item = &*credential;
            let copied = if item.CredentialBlobSize == 0 || item.CredentialBlob.is_null() {
                Vec::new()
            } else {
                slice::from_raw_parts(item.CredentialBlob, item.CredentialBlobSize as usize)
                    .to_vec()
            };
            CredFree(credential.cast());
            copied
        };
        Ok(credential_payload::decode(place, &bytes))
    }

    fn delete(&self, place: &Place) -> Result<(), KeyringError> {
        use std::io;
        use windows_sys::Win32::{
            Foundation::ERROR_NOT_FOUND,
            Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW},
        };

        let target = wide_null(&credential_payload::target_name(place));
        #[expect(unsafe_code, reason = "Win32 Credential Manager is an FFI interface")]
        // SAFETY: `target` is a NUL-terminated UTF-16 string.
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == i32::try_from(ERROR_NOT_FOUND).ok() {
                return Ok(());
            }
            return Err(KeyringError(error.to_string()));
        }
        Ok(())
    }
}

#[cfg(windows)]
fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(any(windows, test))]
mod credential_payload {
    use mia_domain::{KeyringError, Secret};
    use serde::{Deserialize, Serialize};

    use super::Place;

    #[derive(Serialize, Deserialize)]
    struct Stored {
        attributes: Vec<(String, String)>,
        secret: String,
    }

    pub(super) fn target_name(place: &Place) -> String {
        let mut target = String::from("mia:");
        let mut first = true;
        for (key, value) in &place.owner {
            if *key == "application" {
                continue;
            }
            if !first {
                target.push(';');
            }
            first = false;
            target.push_str(key);
            target.push('=');
            for ch in value.chars() {
                match ch {
                    '%' => target.push_str("%25"),
                    '=' => target.push_str("%3D"),
                    ';' => target.push_str("%3B"),
                    ch => target.push(ch),
                }
            }
        }
        target
    }

    pub(super) fn encode(place: &Place, secret: &Secret) -> Result<Vec<u8>, KeyringError> {
        let stored = Stored {
            attributes: place
                .attributes()
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect(),
            secret: secret.expose().to_owned(),
        };
        serde_json::to_vec(&stored).map_err(|error| KeyringError(error.to_string()))
    }

    pub(super) fn decode(place: &Place, blob: &[u8]) -> Option<Secret> {
        let stored: Stored = serde_json::from_slice(blob).ok()?;
        let wanted = place.attributes();
        let matches = wanted.iter().all(|(key, value)| {
            stored
                .attributes
                .iter()
                .any(|(known_key, known_value)| known_key == key && known_value == value)
        });
        matches.then(|| Secret::new(stored.secret))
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

#[cfg(target_os = "linux")]
async fn open() -> oo7::Result<oo7::Keyring> {
    let keyring = oo7::Keyring::new().await?;
    keyring.unlock().await?;
    Ok(keyring)
}

#[cfg(target_os = "linux")]
fn broken(error: oo7::Error) -> KeyringError {
    use oo7::dbus::Error::{Dismissed, ZBus};
    KeyringError(match error {
        oo7::Error::DBus(Dismissed) => "it is locked and was not unlocked".into(),
        oo7::Error::DBus(ZBus(error)) => error.to_string(),
        error => error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{credential_payload::*, *};

    #[test]
    fn credential_targets_and_payloads_keep_owners_and_conditions_apart() {
        let provider = Place::key(Uuid::from_u128(1).into(), "Home").at("https://a.example/v1");
        let moved = Place::key(Uuid::from_u128(1).into(), "Home").at("https://b.example/v1");
        assert_eq!(
            target_name(&provider),
            "mia:provider=00000000-0000-0000-0000-000000000001"
        );
        assert_eq!(target_name(&provider), target_name(&moved));

        let blob = encode(&provider, &Secret::new("sk-live")).unwrap();
        assert_eq!(decode(&provider, &blob), Some(Secret::new("sk-live")));
        assert_eq!(decode(&moved, &blob), None);

        // Escaping delimiters prevents distinct agent/variable pairs from colliding.
        let one = Place::variable(&AgentId("a;variable=x".into()), "TOKEN");
        let two = Place::variable(&AgentId("a".into()), "x;variable=TOKEN");
        assert_ne!(target_name(&one), target_name(&two));
    }
}
