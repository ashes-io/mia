//! Operating remote access from a terminal, and keeping paired environments on a client computer.

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;
use std::{
    fs::{self, OpenOptions},
    io::{self, IsTerminal as _, Write as _},
    path::{Path, PathBuf},
};

use mia_domain::{
    ClientEnvironments, DeviceId, EnvironmentTarget, RemoteChange, RemoteStatus, RemoteTls,
};
use mia_keyring::{Keyring, Place, SystemKeyring};
use mia_link::{Build, Called, StoredTarget, pair_device};
use mia_service::{Call, Desktop, Mia, Reaction, Wish};
use qrcodegen::{QrCode, QrCodeEcc};
use serde::{Deserialize, Serialize};

use crate::{complaint::Complaint, reach};

const DEVICE_FILE: &str = "device.json";

/// All paired remote environments remembered by this client computer, plus whichever environment
/// (this computer or one of `remotes`) is currently active.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentRegistry {
    #[serde(default)]
    pub active: EnvironmentTarget,
    #[serde(default)]
    pub remotes: Vec<StoredTarget>,
}

impl EnvironmentRegistry {
    pub fn active_target(&self) -> Option<&StoredTarget> {
        let EnvironmentTarget::Remote(id) = self.active else {
            return None;
        };
        self.remotes.iter().find(|r| r.device_id == id)
    }

    pub fn to_client(&self) -> ClientEnvironments {
        ClientEnvironments {
            active: self.active,
            remotes: self.remotes.iter().map(StoredTarget::line).collect(),
        }
    }

    fn sanitize(&mut self) {
        if let EnvironmentTarget::Remote(id) = self.active
            && !self.remotes.iter().any(|r| r.device_id == id)
        {
            self.active = EnvironmentTarget::Local;
        }
    }
}

pub fn target_path(data: &Path) -> PathBuf {
    data.join(DEVICE_FILE)
}

pub fn load_registry(data: &Path) -> io::Result<EnvironmentRegistry> {
    let path = target_path(data);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(EnvironmentRegistry::default());
        }
        Err(err) => return Err(err),
    };
    let mut reg: EnvironmentRegistry = serde_json::from_slice(&bytes)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    reg.sanitize();
    Ok(reg)
}

pub fn save_registry(data: &Path, registry: &EnvironmentRegistry) -> io::Result<()> {
    let mut clean = registry.clone();
    clean.sanitize();
    if clean.remotes.is_empty() && clean.active == EnvironmentTarget::Local {
        return match fs::remove_file(target_path(data)) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        };
    }
    mia_store::create_folder(data)?;
    let bytes = serde_json::to_vec_pretty(&clean)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let tmp = data.join(".device.json.tmp");
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, target_path(data))
}

pub fn load_active_target(data: &Path) -> io::Result<Option<StoredTarget>> {
    Ok(load_registry(data)?.active_target().cloned())
}

/// Adds a newly paired remote, replacing any prior entry for the same device or `(address,
/// fingerprint)` (deleting the superseded keyring key), and marks it active.
pub fn add_and_activate(
    data: &Path,
    target: StoredTarget,
    keyring: &dyn Keyring,
) -> io::Result<EnvironmentRegistry> {
    let mut reg = load_registry(data)?;
    let mut superseded = Vec::new();
    reg.remotes.retain(|existing| {
        let same = existing.device_id == target.device_id
            || (existing.address == target.address && existing.fingerprint == target.fingerprint);
        if same && existing.device_id != target.device_id {
            superseded.push((existing.device_id, existing.service_name.clone()));
        }
        !same
    });
    for (old_id, old_name) in superseded {
        let _ = keyring.delete(&Place::device_key(old_id, &old_name));
    }
    reg.active = EnvironmentTarget::Remote(target.device_id);
    reg.remotes.push(target);
    save_registry(data, &reg)?;
    Ok(reg)
}

pub fn set_active(data: &Path, target: EnvironmentTarget) -> io::Result<EnvironmentRegistry> {
    let mut reg = load_registry(data)?;
    if let EnvironmentTarget::Remote(id) = target
        && !reg.remotes.iter().any(|r| r.device_id == id)
    {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no saved environment with id {id}"),
        ));
    }
    reg.active = target;
    save_registry(data, &reg)?;
    Ok(reg)
}

pub fn rename_remote(data: &Path, id: DeviceId, new_name: &str) -> io::Result<EnvironmentRegistry> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "environment name cannot be empty",
        ));
    }
    let mut reg = load_registry(data)?;
    let Some(entry) = reg.remotes.iter_mut().find(|r| r.device_id == id) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no saved environment with id {id}"),
        ));
    };
    entry.service_name = trimmed.to_owned();
    save_registry(data, &reg)?;
    Ok(reg)
}

/// Removes `id`, deletes its device key from `keyring`, and falls back to `Local` if it was
/// active. Returns the updated registry and whether the removed remote was active.
pub fn remove_remote(
    data: &Path,
    id: DeviceId,
    keyring: &dyn Keyring,
) -> io::Result<(EnvironmentRegistry, bool)> {
    let mut reg = load_registry(data)?;
    let Some(pos) = reg.remotes.iter().position(|r| r.device_id == id) else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no saved environment with id {id}"),
        ));
    };
    let removed = reg.remotes.remove(pos);
    let _ = keyring.delete(&Place::device_key(removed.device_id, &removed.service_name));
    let was_active = reg.active == EnvironmentTarget::Remote(id);
    if was_active {
        reg.active = EnvironmentTarget::Local;
    }
    save_registry(data, &reg)?;
    Ok((reg, was_active))
}

pub fn remove_all_remotes(data: &Path, keyring: &dyn Keyring) -> io::Result<()> {
    let reg = load_registry(data)?;
    for remote in &reg.remotes {
        let _ = keyring.delete(&Place::device_key(remote.device_id, &remote.service_name));
    }
    save_registry(data, &EnvironmentRegistry::default())
}

/// Runs `mia devices ...` from a terminal without needing a display.
pub fn devices(mia: &Mia, args: &[&str]) -> Result<(), Complaint> {
    match args {
        [] => {
            let status = status_or_default(mia)?;
            print_status(&status);
            Ok(())
        }
        ["on", rest @ ..] => turn_on(mia, rest),
        ["off"] => {
            if has_running_or_saved(mia)? {
                let status = ask_service(mia, Wish::ChangeRemote(RemoteChange::SetEnabled(false)))?;
                print_status(&status);
            } else {
                print_status(&RemoteStatus::default());
            }
            Ok(())
        }
        ["pair", rest @ ..] => pair(mia, rest),
        ["turn-away", who] => turn_away(mia, who),
        _ => Err(Complaint::other(
            mia_language::Language::of_system().usage(),
        )),
    }
}

/// Runs `mia connect <CODE> [--name <NAME>]` on a client computer.
pub fn connect(mia: &Mia, args: &[&str]) -> Result<(), Complaint> {
    let mut code = None;
    let mut name = None;
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        match arg {
            "--name" => {
                name = Some(
                    iter.next()
                        .ok_or_else(|| Complaint::other("missing device name after --name"))?
                        .to_owned(),
                );
            }
            value if !value.starts_with('-') && code.is_none() => code = Some(value),
            _ => {
                return Err(Complaint::other(
                    mia_language::Language::of_system().usage(),
                ));
            }
        }
    }
    let code = code.ok_or_else(|| Complaint::other("missing pairing code"))?;
    let device_name = name.unwrap_or_else(default_device_name);
    let build = Build::of_this_program()?;
    let (target, _caller) = pair_device(code, &device_name, &SystemKeyring, &build)
        .map_err(|e| Complaint::other(mia_language::Language::of_system().connect_error(&e)))?;
    let (service_name, address) = (target.service_name.clone(), target.address.clone());
    add_and_activate(&mia.data, target, &SystemKeyring)?;
    println!("connected to {service_name} ({address})");
    Ok(())
}

/// Runs `mia disconnect [--all | <NAME|ID>]` on a client computer.
pub fn disconnect(mia: &Mia, args: &[&str]) -> Result<(), Complaint> {
    match args {
        [] => {
            let reg = load_registry(&mia.data)?;
            match reg.active {
                EnvironmentTarget::Local => println!("already on this computer"),
                EnvironmentTarget::Remote(id) => {
                    remove_remote(&mia.data, id, &SystemKeyring)?;
                    println!("disconnected");
                }
            }
            Ok(())
        }
        ["--all"] => {
            remove_all_remotes(&mia.data, &SystemKeyring)?;
            println!("disconnected");
            Ok(())
        }
        [who] if !who.starts_with('-') => {
            let reg = load_registry(&mia.data)?;
            let target = resolve_remote(&reg, who)?;
            remove_remote(&mia.data, target.device_id, &SystemKeyring)?;
            println!("removed {} ({})", target.service_name, target.address);
            Ok(())
        }
        _ => Err(Complaint::other(
            mia_language::Language::of_system().usage(),
        )),
    }
}

/// Runs `mia env [use <local|NAME|ID> | rename <NAME|ID> <NEW> | remove <NAME|ID>]`.
pub fn env_command(mia: &Mia, args: &[&str]) -> Result<(), Complaint> {
    match args {
        [] => {
            let reg = load_registry(&mia.data)?;
            let local_mark = if reg.active == EnvironmentTarget::Local {
                "*"
            } else {
                " "
            };
            println!("{local_mark} local  This computer");
            for remote in &reg.remotes {
                let mark = if reg.active == EnvironmentTarget::Remote(remote.device_id) {
                    "*"
                } else {
                    " "
                };
                println!(
                    "{mark} {}  {}  {}",
                    remote.device_id, remote.service_name, remote.address
                );
            }
            Ok(())
        }
        ["use", target] => {
            if *target == "local" {
                set_active(&mia.data, EnvironmentTarget::Local)?;
                println!("active: local");
                return Ok(());
            }
            let reg = load_registry(&mia.data)?;
            let remote = resolve_remote(&reg, target)?;
            set_active(&mia.data, EnvironmentTarget::Remote(remote.device_id))?;
            println!("active: {} ({})", remote.service_name, remote.address);
            Ok(())
        }
        ["rename", who, new_name] => {
            let reg = load_registry(&mia.data)?;
            let remote = resolve_remote(&reg, who)?;
            rename_remote(&mia.data, remote.device_id, new_name)?;
            println!("renamed {} -> {}", remote.service_name, new_name.trim());
            Ok(())
        }
        ["remove", who] => {
            let reg = load_registry(&mia.data)?;
            let remote = resolve_remote(&reg, who)?;
            remove_remote(&mia.data, remote.device_id, &SystemKeyring)?;
            println!("removed {} ({})", remote.service_name, remote.address);
            Ok(())
        }
        _ => Err(Complaint::other(
            mia_language::Language::of_system().usage(),
        )),
    }
}

fn resolve_remote<'a>(
    reg: &'a EnvironmentRegistry,
    who: &str,
) -> Result<&'a StoredTarget, Complaint> {
    let matches: Vec<_> = reg
        .remotes
        .iter()
        .filter(|r| r.device_id.to_string() == who || r.service_name == who)
        .collect();
    match &matches[..] {
        [] => Err(Complaint::other(format!(
            "no saved environment named {who}"
        ))),
        [one] => Ok(*one),
        _ => Err(Complaint::other(format!(
            "more than one environment is named {who}; give its identifier instead"
        ))),
    }
}

fn turn_on(mia: &Mia, args: &[&str]) -> Result<(), Complaint> {
    let mut changes = Vec::new();
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        match arg {
            "--proxy" => changes.push(RemoteChange::SetTls(RemoteTls::Proxy)),
            "--tls" => changes.push(RemoteChange::SetTls(RemoteTls::Own)),
            "--port" => {
                let raw = iter
                    .next()
                    .ok_or_else(|| Complaint::other("missing port after --port"))?;
                let port: u16 = raw
                    .parse()
                    .map_err(|_| Complaint::other(format!("invalid port: {raw}")))?;
                changes.push(RemoteChange::SetPort(port));
            }
            "--address" => {
                let addr = iter
                    .next()
                    .ok_or_else(|| Complaint::other("missing address after --address"))?;
                let value = (!addr.trim().is_empty()).then(|| addr.trim().to_owned());
                changes.push(RemoteChange::SetPublicAddress(value));
            }
            "--name" => {
                let name = iter
                    .next()
                    .ok_or_else(|| Complaint::other("missing name after --name"))?;
                changes.push(RemoteChange::SetServiceName(name.to_owned()));
            }
            _ => {
                return Err(Complaint::other(
                    mia_language::Language::of_system().usage(),
                ));
            }
        }
    }
    changes.push(RemoteChange::SetEnabled(true));
    let mut status = RemoteStatus::default();
    for change in changes {
        status = ask_service(mia, Wish::ChangeRemote(change))?;
    }
    print_status(&status);
    Ok(())
}

fn pair(mia: &Mia, args: &[&str]) -> Result<(), Complaint> {
    let mut address = None;
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        match arg {
            "--address" => {
                let addr = iter
                    .next()
                    .ok_or_else(|| Complaint::other("missing address after --address"))?;
                if !addr.trim().is_empty() {
                    address = Some(addr.trim().to_owned());
                }
            }
            _ => {
                return Err(Complaint::other(
                    mia_language::Language::of_system().usage(),
                ));
            }
        }
    }
    let status = ask_service(
        mia,
        Wish::ChangeRemote(RemoteChange::PairDevice { address }),
    )?;
    let offer = status
        .pairing
        .ok_or_else(|| Complaint::other("no pairing code was created"))?;
    // An old Windows console would show the colors as text.
    if cfg!(unix)
        && io::stdout().is_terminal()
        && let Some(drawn) = scannable(&offer.code)
    {
        print!("{drawn}");
    }
    println!("{}", offer.code);
    println!("expires: {}", offer.expires_at);
    Ok(())
}

/// The code as a QR code that a phone scans from the terminal, in half blocks, black on white
/// whatever the terminal's own colors are. `None` if it is too long for one.
fn scannable(code: &str) -> Option<String> {
    const QUIET: i32 = 4;
    let code = QrCode::encode_text(code, QrCodeEcc::Low).ok()?;
    let across = -QUIET..code.size() + QUIET;
    let row = |y| {
        let blocks: String = across
            .clone()
            .map(
                |x| match (code.get_module(x, y), code.get_module(x, y + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                },
            )
            .collect();
        format!("\x1b[38;5;16;48;5;231m{blocks}\x1b[0m\n")
    };
    Some(across.clone().step_by(2).map(row).collect())
}

fn turn_away(mia: &Mia, who: &str) -> Result<(), Complaint> {
    let status = ask_service(mia, Wish::RemoteStatus)?;
    let matches: Vec<_> = status
        .devices
        .iter()
        .filter(|d| d.id.to_string() == who || d.name == who)
        .collect();
    let device = match &matches[..] {
        [] => return Err(Complaint::other(format!("no paired device named {who}"))),
        [one] => (*one).clone(),
        _ => {
            return Err(Complaint::other(format!(
                "more than one device is named {who}; give its identifier instead"
            )));
        }
    };
    let _ = ask_service(mia, Wish::ChangeRemote(RemoteChange::TurnAway(device.id)))?;
    println!("turned away {} ({})", device.name, device.id);
    Ok(())
}

fn has_running_or_saved(mia: &Mia) -> Result<bool, Complaint> {
    let build = Build::of_this_program()?;
    if matches!(mia_link::call(&mia.run, &build)?, Called::Service(_)) {
        return Ok(true);
    }
    Ok(mia.data.join("remote/remote.json").exists())
}

fn status_or_default(mia: &Mia) -> Result<RemoteStatus, Complaint> {
    if !has_running_or_saved(mia)? {
        return Ok(RemoteStatus::default());
    }
    ask_service(mia, Wish::RemoteStatus)
}

fn ask_service(mia: &Mia, wish: Wish) -> Result<RemoteStatus, Complaint> {
    let build = Build::of_this_program()?;
    let call = Call {
        wish,
        desktop: Desktop::here(),
    };
    loop {
        let caller = reach(mia, &build)?;
        let Ok(reaction) = caller.ask(serde_json::to_value(&call)?) else {
            continue;
        };
        return match serde_json::from_value(reaction)? {
            Reaction::Remote(Ok(status)) => Ok(status),
            Reaction::Remote(Err(reason)) => Err(Complaint::Other(reason)),
            Reaction::Done | Reaction::OpenWindow(_) => {
                Err(Complaint::other("unexpected reply from service"))
            }
        };
    }
}

fn print_status(status: &RemoteStatus) {
    let mode = match (status.enabled, status.tls) {
        (false, _) => "off",
        (true, RemoteTls::Own) => "on (TLS)",
        (true, RemoteTls::Proxy) => "on (proxy)",
    };
    println!("remote access: {mode}");
    if !status.service_name.is_empty() {
        println!("name: {}", status.service_name);
    }
    if !status.addresses.is_empty() {
        println!("listening: {}", status.addresses.join(" "));
    }
    if let Some(addr) = &status.public_address {
        println!("address: {addr}");
    }
    if !status.fingerprint.is_empty() {
        println!("certificate: {}", status.fingerprint);
    }
    if status.devices.is_empty() {
        println!("devices: none");
    } else {
        println!("devices:");
        for device in &status.devices {
            let state = if device.connected {
                "connected".to_owned()
            } else if let Some(seen) = device.last_seen {
                format!("last seen {seen}")
            } else {
                format!("paired {}", device.paired_at)
            };
            println!("  {}  {}  {}", device.id, device.name, state);
        }
    }
}

pub fn default_device_name() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mia".into())
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;

    use mia_domain::Secret;
    use mia_keyring::MemoryKeyring;
    use uuid::Uuid;

    use super::*;

    fn target(seed: u128, name: &str, address: &str, fp: Option<&str>) -> StoredTarget {
        StoredTarget {
            device_id: Uuid::from_u128(seed).into(),
            device_name: "Laptop".into(),
            service_name: name.into(),
            address: address.into(),
            fingerprint: fp.map(str::to_owned),
            data_folder: None,
        }
    }

    #[test]
    fn registry_adds_deduplicates_switches_renames_and_cleans_keyring_on_removal() {
        let dir = tempfile::tempdir().unwrap();
        let keyring = MemoryKeyring::new();

        let studio1 = target(10, "studio", "10.0.0.1:7443", Some("fp-studio"));
        keyring
            .store(
                &Place::device_key(studio1.device_id, &studio1.service_name),
                &Secret::new("key-10"),
            )
            .unwrap();
        let reg = add_and_activate(dir.path(), studio1.clone(), &keyring).unwrap();
        assert_eq!(reg.active, EnvironmentTarget::Remote(studio1.device_id));
        assert_eq!(reg.remotes.len(), 1);
        #[cfg(unix)]
        {
            let mode = fs::metadata(target_path(dir.path()))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Adding a second distinct remote keeps both and activates the new one.
        let prod = target(20, "prod", "10.0.0.2:7443", Some("fp-prod"));
        keyring
            .store(
                &Place::device_key(prod.device_id, &prod.service_name),
                &Secret::new("key-20"),
            )
            .unwrap();
        let reg = add_and_activate(dir.path(), prod.clone(), &keyring).unwrap();
        assert_eq!(reg.active, EnvironmentTarget::Remote(prod.device_id));
        assert_eq!(reg.remotes.len(), 2);

        // Re-pairing the same (address, fingerprint) replaces the old entry and deletes its key.
        let studio2 = target(11, "studio", "10.0.0.1:7443", Some("fp-studio"));
        keyring
            .store(
                &Place::device_key(studio2.device_id, &studio2.service_name),
                &Secret::new("key-11"),
            )
            .unwrap();
        let reg = add_and_activate(dir.path(), studio2.clone(), &keyring).unwrap();
        assert_eq!(reg.active, EnvironmentTarget::Remote(studio2.device_id));
        assert_eq!(reg.remotes.len(), 2);
        assert!(
            keyring
                .find(&Place::device_key(studio1.device_id, "studio"))
                .unwrap()
                .is_none()
        );
        assert!(
            keyring
                .find(&Place::device_key(studio2.device_id, "studio"))
                .unwrap()
                .is_some()
        );

        // Switching to Local keeps saved remotes intact.
        let reg = set_active(dir.path(), EnvironmentTarget::Local).unwrap();
        assert_eq!(reg.active, EnvironmentTarget::Local);
        assert_eq!(reg.remotes.len(), 2);
        assert_eq!(load_active_target(dir.path()).unwrap(), None);

        // Renaming preserves keyring lookup (owner keys strictly on device_id).
        let reg = rename_remote(dir.path(), studio2.device_id, "  home-studio  ").unwrap();
        assert_eq!(
            reg.remotes
                .iter()
                .find(|r| r.device_id == studio2.device_id)
                .unwrap()
                .service_name,
            "home-studio"
        );
        assert!(
            keyring
                .find(&Place::device_key(studio2.device_id, "home-studio"))
                .unwrap()
                .is_some()
        );
        assert!(rename_remote(dir.path(), studio2.device_id, "   ").is_err());

        // Switching to prod and removing inactive studio keeps prod active.
        set_active(dir.path(), EnvironmentTarget::Remote(prod.device_id)).unwrap();
        let (reg, was_active) = remove_remote(dir.path(), studio2.device_id, &keyring).unwrap();
        assert!(!was_active);
        assert_eq!(reg.active, EnvironmentTarget::Remote(prod.device_id));
        assert!(
            keyring
                .find(&Place::device_key(studio2.device_id, "home-studio"))
                .unwrap()
                .is_none()
        );

        // Removing the last (and active) remote falls back to Local and deletes device.json.
        let (reg, was_active) = remove_remote(dir.path(), prod.device_id, &keyring).unwrap();
        assert!(was_active);
        assert_eq!(reg.active, EnvironmentTarget::Local);
        assert!(reg.remotes.is_empty());
        assert!(!target_path(dir.path()).exists());
    }

    #[test]
    fn a_pairing_code_is_drawn_for_a_camera_in_half_blocks_black_on_white() {
        let drawn = scannable("mia1-eyJhIjoiMTkyLjAuMi4yMDo3NDQzIn0").unwrap();
        let rows: Vec<&str> = drawn
            .lines()
            .map(|row| {
                row.strip_prefix("\x1b[38;5;16;48;5;231m")
                    .and_then(|row| row.strip_suffix("\x1b[0m"))
                    .expect("every row sets its colors and puts them back")
            })
            .collect();

        // White around the corner by which a camera finds the code.
        let corner = [
            "            ",
            "            ",
            "    █▀▀▀▀▀█ ",
            "    █ ███ █ ",
            "    █ ▀▀▀ █ ",
            "    ▀▀▀▀▀▀▀ ",
        ];
        for (row, expected) in rows.iter().zip(corner) {
            assert!(row.starts_with(expected), "{row:?}");
        }
        let across = rows[0].chars().count();
        assert!(rows.iter().all(|row| row.chars().count() == across));
        assert_eq!(rows.len(), across.div_ceil(2), "as high as wide");
    }

    #[test]
    fn dangling_active_remote_id_sanitizes_back_to_local() {
        let dir = tempfile::tempdir().unwrap();
        let missing = DeviceId::from(Uuid::from_u128(999));
        let broken = EnvironmentRegistry {
            active: EnvironmentTarget::Remote(missing),
            remotes: vec![target(1, "studio", "10.0.0.1:7443", None)],
        };
        fs::write(
            target_path(dir.path()),
            serde_json::to_vec_pretty(&broken).unwrap(),
        )
        .unwrap();

        let loaded = load_registry(dir.path()).unwrap();
        assert_eq!(loaded.active, EnvironmentTarget::Local);
        assert_eq!(loaded.remotes.len(), 1);
    }
}
