//! Both the system's keyring and the stand-in follow the same rules.

#[cfg(unix)]
#[path = "../../models/tests/common/desktop.rs"]
mod desktop;

#[cfg(unix)]
use desktop::Desktop;
use mia_domain::{AgentId, DeviceId, ProviderId, Secret};
use mia_keyring::{Keyring, MemoryKeyring, Place, SystemKeyring};
use uuid::Uuid;

const KEY: &str = "sk-QZQZQZQZQZQZQZQZQZQZQZQZQZQZQZQZ";

fn id(n: u128) -> ProviderId {
    Uuid::from_u128(n).into()
}

fn check_available(keyring: &dyn Keyring) {
    let home = Place::key(id(1), "Home").at("https://api.example.com/v1");
    assert_eq!(keyring.find(&home).unwrap(), None);

    keyring.store(&home, &Secret::new("sk-first")).unwrap();
    keyring.store(&home, &Secret::new(KEY)).unwrap();
    assert_eq!(keyring.find(&home).unwrap(), Some(Secret::new(KEY)));

    // Another address, or another provider at the same address, gets nothing.
    let moved = Place::key(id(1), "Home").at("https://api.example.com/v2");
    assert_eq!(keyring.find(&moved).unwrap(), None);
    let other = Place::key(id(2), "Other").at("https://api.example.com/v1");
    assert_eq!(keyring.find(&other).unwrap(), None);
    keyring.store(&other, &Secret::new("sk-other")).unwrap();

    // Storing for a new address removes the key of the old one.
    keyring.store(&moved, &Secret::new("sk-moved")).unwrap();
    assert_eq!(keyring.find(&moved).unwrap(), Some(Secret::new("sk-moved")));
    assert_eq!(keyring.find(&home).unwrap(), None);

    // Deleting removes whatever address the provider had, leaving others untouched.
    keyring.delete(&Place::key(id(1), "Home")).unwrap();
    assert_eq!(keyring.find(&moved).unwrap(), None);
    assert_eq!(keyring.find(&other).unwrap(), Some(Secret::new("sk-other")));

    // Agent variables stay apart by agent and by variable name.
    let claude = Place::variable(&AgentId("claude".into()), "TOKEN");
    let codex = Place::variable(&AgentId("codex".into()), "TOKEN");
    keyring.store(&codex, &Secret::new("other")).unwrap();
    keyring.store(&claude, &Secret::new(KEY)).unwrap();
    assert_eq!(keyring.find(&claude).unwrap(), Some(Secret::new(KEY)));
    assert_eq!(keyring.find(&codex).unwrap(), Some(Secret::new("other")));
    keyring.delete(&claude).unwrap();
    assert_eq!(keyring.find(&claude).unwrap(), None);
    assert_eq!(keyring.find(&codex).unwrap(), Some(Secret::new("other")));

    // Device keys stay apart by device identifier.
    let first_device = Place::device_key(DeviceId::from(Uuid::from_u128(10)), "studio.example");
    let second_device = Place::device_key(DeviceId::from(Uuid::from_u128(11)), "other.example");
    keyring
        .store(&first_device, &Secret::new("ed25519-one"))
        .unwrap();
    keyring
        .store(&second_device, &Secret::new("ed25519-two"))
        .unwrap();
    assert_eq!(
        keyring.find(&first_device).unwrap(),
        Some(Secret::new("ed25519-one"))
    );
    keyring.delete(&first_device).unwrap();
    assert_eq!(keyring.find(&first_device).unwrap(), None);
    assert_eq!(
        keyring.find(&second_device).unwrap(),
        Some(Secret::new("ed25519-two"))
    );
}

fn check_unavailable(keyring: &dyn Keyring) {
    let home = Place::key(id(1), "Home").at("https://api.example.com/v1");
    for error in [
        keyring.store(&home, &Secret::new(KEY)).unwrap_err(),
        keyring.find(&home).unwrap_err(),
        keyring.delete(&home).unwrap_err(),
    ] {
        let words = format!("{error} {error:?}");
        assert!(!words.is_empty());
        assert!(!words.contains("QZQZ"), "{words}");
    }
}

#[test]
fn the_stand_in_keyring_keeps_replaces_removes_and_fails_like_the_real_one() {
    let keyring = MemoryKeyring::new();
    check_available(&keyring);

    keyring.lock();
    check_unavailable(&keyring);

    keyring.remove();
    check_unavailable(&keyring);
}

#[cfg(unix)]
#[test]
fn the_system_keyring_keeps_replaces_and_removes_secrets() {
    let printed = Desktop::start().run("use_the_system_keyring");
    assert!(!printed.contains("QZQZ"), "{printed}");
}

#[test]
#[ignore = "started by another test"]
fn use_the_system_keyring() {
    check_available(&SystemKeyring);
}

#[cfg(unix)]
#[test]
fn a_locked_or_missing_system_keyring_says_so_without_revealing_anything() {
    let mut desktop = Desktop::locked();
    let printed = desktop.run("miss_the_system_keyring");
    assert!(!printed.contains("QZQZ"), "{printed}");
    desktop.bus = "unix:path=/nowhere".into();
    let printed = desktop.run("miss_the_system_keyring");
    assert!(!printed.contains("QZQZ"), "{printed}");
}

#[cfg(unix)]
#[test]
#[ignore = "started by another test"]
fn miss_the_system_keyring() {
    check_unavailable(&SystemKeyring);
}
