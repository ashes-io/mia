use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{DeviceId, any_path};

/// How connections from other computers are encrypted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteTls {
    /// mia listens with its own self-generated certificate, pinned by the pairing code.
    #[default]
    Own,
    /// mia listens on `127.0.0.1` only without TLS, leaving TLS or a tunnel to the user's proxy.
    Proxy,
}

/// A paired computer that may open windows of this service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: DeviceId,
    pub name: String,
    pub paired_at: Timestamp,
    pub last_seen: Option<Timestamp>,
    pub connected: bool,
}

/// A one-time code that lets one new device pair within ten minutes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingOffer {
    pub code: String,
    pub expires_at: Timestamp,
}

/// How access from other computers stands right now on the service.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteStatus {
    pub enabled: bool,
    pub service_name: String,
    pub tls: RemoteTls,
    pub port: u16,
    pub public_address: Option<String>,
    pub addresses: Vec<String>,
    pub fingerprint: String,
    pub pairing: Option<PairingOffer>,
    pub devices: Vec<PairedDevice>,
}

/// Something the user changes about access from other computers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteChange {
    SetEnabled(bool),
    SetTls(RemoteTls),
    SetPort(u16),
    SetPublicAddress(Option<String>),
    SetServiceName(String),
    PairDevice { address: Option<String> },
    CancelPairing,
    TurnAway(DeviceId),
}

/// Which other computer a window shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteLine {
    pub device_id: DeviceId,
    pub service_name: String,
    pub address: String,
}

/// Why pairing with or connecting to a remote Mia service failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConnectError {
    #[error("the pairing code is not valid")]
    InvalidCode,
    #[error("the pairing code was rejected, expired, or used already")]
    CodeRejected,
    #[error("the certificate of the other computer does not match the pairing code")]
    UntrustedCertificate,
    #[error("this device was turned away or access from other computers is off")]
    TurnedAway,
    #[error("too many attempts; wait a moment and try again")]
    TooManyAttempts,
    #[error(
        "the other computer runs Mia {service_version}, and this computer has {window_version}"
    )]
    VersionMismatch {
        service_version: String,
        window_version: String,
    },
    #[error("an unencrypted address is allowed only on 127.0.0.1 or ::1")]
    UnencryptedAddress,
    #[error("{0}")]
    Keyring(String),
    #[error("{0}")]
    Unreachable(String),
}

impl ConnectError {
    /// Whether retrying automatically cannot succeed until the user intervenes.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            Self::InvalidCode
                | Self::CodeRejected
                | Self::UntrustedCertificate
                | Self::TurnedAway
                | Self::VersionMismatch { .. }
                | Self::UnencryptedAddress
                | Self::Keyring(_)
        )
    }
}

/// Which Mia service the client window connects to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EnvironmentTarget {
    /// The service running on this computer.
    #[default]
    Local,
    /// A paired remote service, identified by this client's device identifier there.
    Remote(DeviceId),
}

/// All environments stored on this client: this computer is always available alongside `remotes`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientEnvironments {
    #[serde(default)]
    pub active: EnvironmentTarget,
    #[serde(default)]
    pub remotes: Vec<RemoteLine>,
}

impl ClientEnvironments {
    /// The paired remote service currently active, or `None` when working on this computer.
    pub fn active_remote(&self) -> Option<&RemoteLine> {
        let EnvironmentTarget::Remote(id) = self.active else {
            return None;
        };
        self.remotes.iter().find(|r| r.device_id == id)
    }
}

/// One entry inside a folder on the service's machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderEntry {
    pub name: String,
    #[serde(with = "any_path")]
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_executable: bool,
}

/// What lies inside a folder on the service's machine, for choosing a project or a browser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderListing {
    #[serde(with = "any_path")]
    pub path: PathBuf,
    #[serde(with = "any_path::option")]
    pub parent: Option<PathBuf>,
    pub entries: Vec<FolderEntry>,
}
