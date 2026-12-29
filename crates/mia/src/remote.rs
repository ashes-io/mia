//! Operating remote access from a terminal, and keeping the paired target on a client computer.

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use mia_domain::{RemoteChange, RemoteStatus, RemoteTls};
use mia_keyring::{Keyring as _, Place, SystemKeyring};
use mia_link::{Build, Called, End, StoredTarget, pair_device};
use mia_service::{Call, Desktop, Mia, Reaction, Wish};

use crate::{complaint::Complaint, reach};

const DEVICE_FILE: &str = "device.json";

pub fn target_path(data: &Path) -> PathBuf {
    data.join(DEVICE_FILE)
}

pub fn load_target(data: &Path) -> io::Result<Option<StoredTarget>> {
    let path = target_path(data);
    match fs::read(&path) {
        Ok(bytes) => {
            let target = serde_json::from_slice(&bytes)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            Ok(Some(target))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

pub fn save_target(data: &Path, target: &StoredTarget) -> io::Result<()> {
    mia_store::create_folder(data)?;
    let bytes = serde_json::to_vec_pretty(target)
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

pub fn remove_target(data: &Path) -> io::Result<()> {
    if let Ok(Some(target)) = load_target(data) {
        let place = Place::device_key(target.device_id, &target.service_name);
        let _ = SystemKeyring.delete(&place);
    }
    match fs::remove_file(target_path(data)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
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
        .map_err(|e| Complaint::other(e.to_string()))?;
    save_target(&mia.data, &target)?;
    let _ = mia_link::end(&mia.run, End::WhenIdle);
    println!("connected to {} ({})", target.service_name, target.address);
    Ok(())
}

/// Runs `mia disconnect` on a client computer.
pub fn disconnect(mia: &Mia) -> Result<(), Complaint> {
    remove_target(&mia.data)?;
    println!("disconnected");
    Ok(())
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
    println!("{}", offer.code);
    println!("expires: {}", offer.expires_at);
    Ok(())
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
