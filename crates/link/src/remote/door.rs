//! The service's end: it listens, pairs devices, and lets in those that it knows.

use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, OpenOptions},
    io::{self, Write as _},
    net::{IpAddr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{
    fs::Permissions,
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    DeviceId, PairedDevice, PairingOffer, Refused, RemoteChange, RemoteStatus, RemoteTls,
};
use ring::{
    rand::{SecureRandom as _, SystemRandom},
    signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey},
};
use rustls::{
    Connection, ServerConfig, ServerConnection,
    crypto::aws_lc_rs::default_provider,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq as _;
use tungstenite::protocol::Role;
use uuid::Uuid;

use super::{
    CODE_PREFIX, Challenge, CodePayload, DEFAULT_PRE_AUTH_DEADLINE, Knock, PROTOCOL,
    PreAuthCarrier, RemoteRefusal, TlsCarrier, Welcome, auth_transcript, hex_encode, lock,
    sanitize_name, say_frame, sha256, understands,
};
use crate::{Build, Carrier, Doorway, frames, meeting::hear};

const DEFAULT_PORT: u16 = 7443;
const DEFAULT_CODE_LIFETIME: Duration = Duration::from_secs(600);
const MAX_TRYING: usize = 8;
const MAX_FAILURES: usize = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(10);
const LAST_SEEN_SAVE_INTERVAL: SignedDuration = SignedDuration::from_secs(60);

/// Self-generated X.509v3 Ed25519 TLS certificate and PKCS#8 private key of a service.
#[derive(Clone)]
pub struct Certificate {
    pub der: Vec<u8>,
    pub key_pkcs8: Vec<u8>,
    pub fingerprint: [u8; 32],
}

impl Certificate {
    /// Loads the certificate and private key from `folder`, or generates new ones with `0600`
    /// permissions on the private key.
    pub fn load_or_create(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let cert_path = folder.join("certificate.der");
        let key_path = folder.join("certificate.key");
        if cert_path.is_file() && key_path.is_file() {
            #[cfg(unix)]
            fs::set_permissions(&key_path, Permissions::from_mode(0o600))?;
            let der = fs::read(&cert_path)?;
            let key_pkcs8 = fs::read(&key_path)?;
            if Ed25519KeyPair::from_pkcs8(&key_pkcs8).is_ok() && !der.is_empty() {
                let fingerprint = sha256(&der);
                return Ok(Self {
                    der,
                    key_pkcs8,
                    fingerprint,
                });
            }
        }
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
            .map_err(|_| io::Error::other("cannot generate Ed25519 key"))?;
        let key_pkcs8 = pkcs8.as_ref().to_vec();
        let pair = Ed25519KeyPair::from_pkcs8(&key_pkcs8)
            .map_err(|_| io::Error::other("invalid Ed25519 key"))?;
        let mut serial = [0_u8; 16];
        rng.fill(&mut serial)
            .map_err(|_| io::Error::other("cannot draw random serial"))?;
        serial[0] = (serial[0] & 0x7f) | 0x01;
        let der = build_self_signed_ed25519_cert(&pair, &serial);
        write_private(&key_path, &key_pkcs8)?;
        fs::write(&cert_path, &der)?;
        let fingerprint = sha256(&der);
        Ok(Self {
            der,
            key_pkcs8,
            fingerprint,
        })
    }

    pub fn fingerprint_hex(&self) -> String {
        hex_encode(&self.fingerprint)
    }

    fn server_config(&self) -> io::Result<Arc<ServerConfig>> {
        let cert = CertificateDer::from(self.der.clone());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_pkcs8.clone()));
        let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Arc::new(config))
    }
}

/// Builds a self-signed X.509v3 DER certificate for an Ed25519 keypair (`CN=mia`, SAN `dNSName=mia`).
fn build_self_signed_ed25519_cert(pair: &Ed25519KeyPair, serial: &[u8; 16]) -> Vec<u8> {
    // OID 1.3.101.112 (id-Ed25519), parameters MUST be absent per RFC 8410.
    let alg_ed25519 = der_seq(&[&der_tlv(0x06, &[0x2b, 0x65, 0x70])]);
    // Name: CN=mia (OID 2.5.4.3 = 55 04 03)
    let cn_atv = der_seq(&[&der_tlv(0x06, &[0x55, 0x04, 0x03]), &der_tlv(0x0c, b"mia")]);
    let name = der_seq(&[&der_tlv(0x31, &cn_atv)]);
    // Validity: 2025-01-01 to 2075-01-01 UTC
    let validity = der_seq(&[
        &der_tlv(0x17, b"250101000000Z"),
        &der_tlv(0x18, b"20750101000000Z"),
    ]);
    // SubjectPublicKeyInfo
    let mut pub_bits = Vec::with_capacity(33);
    pub_bits.push(0x00);
    pub_bits.extend_from_slice(pair.public_key().as_ref());
    let spki = der_seq(&[&alg_ed25519, &der_tlv(0x03, &pub_bits)]);
    // Extensions: subjectAltName (2.5.29.17 = 55 1d 11) -> GeneralNames { dNSName [2] "mia" }
    let san_value = der_seq(&[&der_tlv(0x82, b"mia")]);
    let san_ext = der_seq(&[
        &der_tlv(0x06, &[0x55, 0x1d, 0x11]),
        &der_tlv(0x04, &san_value),
    ]);
    let extensions = der_tlv(0xa3, &der_seq(&[&san_ext]));

    let tbs = der_seq(&[
        &der_tlv(0xa0, &der_tlv(0x02, &[0x02])), // version v3 (2)
        &der_tlv(0x02, serial),
        &alg_ed25519,
        &name,
        &validity,
        &name,
        &spki,
        &extensions,
    ]);
    let sig = pair.sign(&tbs);
    let mut sig_bits = Vec::with_capacity(65);
    sig_bits.push(0x00);
    sig_bits.extend_from_slice(sig.as_ref());
    der_seq(&[&tbs, &alg_ed25519, &der_tlv(0x03, &sig_bits)])
}

fn der_tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + body.len());
    out.push(tag);
    let len = body.len();
    if len < 128 {
        out.push(len as u8);
    } else if len < 256 {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xff) as u8);
    }
    out.extend_from_slice(body);
    out
}

fn der_seq(parts: &[&[u8]]) -> Vec<u8> {
    let total: usize = parts.iter().map(|p| p.len()).sum();
    let mut body = Vec::with_capacity(total);
    for part in parts {
        body.extend_from_slice(part);
    }
    der_tlv(0x30, &body)
}

/// Opens a full-duplex TLS connection as the service.
pub fn tls_server(
    stream: TcpStream,
    cert: &Certificate,
    timeout: Duration,
) -> io::Result<Arc<dyn Carrier>> {
    let carrier = establish_tls_server(stream, &cert.server_config()?, Instant::now() + timeout)?;
    Ok(Arc::new(carrier))
}

fn establish_tls_server(
    stream: TcpStream,
    config: &Arc<ServerConfig>,
    deadline: Instant,
) -> io::Result<TlsCarrier> {
    let conn = ServerConnection::new(config.clone())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    TlsCarrier::establish(stream, Connection::Server(conn), deadline)
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredDevice {
    id: DeviceId,
    name: String,
    public_key: [u8; 32],
    paired_at: Timestamp,
    last_seen: Option<Timestamp>,
}

#[derive(Clone, Serialize, Deserialize)]
struct PersistedRemote {
    enabled: bool,
    service_name: String,
    tls: RemoteTls,
    port: u16,
    public_address: Option<String>,
    devices: Vec<StoredDevice>,
}

impl Default for PersistedRemote {
    fn default() -> Self {
        Self {
            enabled: false,
            service_name: default_service_name(),
            tls: RemoteTls::Own,
            port: DEFAULT_PORT,
            public_address: None,
            devices: Vec::new(),
        }
    }
}

struct ActivePairing {
    code: String,
    secret_hash: [u8; 32],
    expires_at: Timestamp,
    deadline: Instant,
}

struct ListenerHandle {
    port: u16,
    stop: Arc<AtomicBool>,
    poke_addr: SocketAddr,
    join: Option<thread::JoinHandle<()>>,
}

type DeviceCarriers = BTreeMap<DeviceId, Vec<(u64, Arc<dyn Carrier>)>>;

struct DoorState {
    persisted: PersistedRemote,
    saved_seen: BTreeMap<DeviceId, Timestamp>,
    pairing: Option<ActivePairing>,
    listener: Option<ListenerHandle>,
    active_carriers: DeviceCarriers,
    next_conn_id: u64,
    failures: VecDeque<Instant>,
}

struct Door {
    folder: PathBuf,
    build: Build,
    doorway: Doorway,
    cert: Certificate,
    tls_config: Arc<ServerConfig>,
    pre_auth_deadline: Duration,
    code_lifetime: Duration,
    trying: AtomicUsize,
    state: Mutex<DoorState>,
}

struct DoorOwner(Arc<Door>);

impl std::ops::Deref for DoorOwner {
    type Target = Arc<Door>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for DoorOwner {
    fn drop(&mut self) {
        self.0.stop_listener();
        self.0.disconnect_all();
        let state = lock(&self.0.state);
        let dirty = state
            .persisted
            .devices
            .iter()
            .any(|d| d.last_seen != state.saved_seen.get(&d.id).copied());
        if dirty {
            let _ = self.0.save(&state.persisted);
        }
    }
}

/// Listens for paired computers when the user has turned that on.
#[derive(Clone)]
pub struct RemoteDoor(Arc<DoorOwner>);

impl RemoteDoor {
    pub fn open(folder: &Path, build: Build, doorway: Doorway) -> io::Result<Self> {
        Self::with_limits(
            folder,
            build,
            doorway,
            DEFAULT_PRE_AUTH_DEADLINE,
            DEFAULT_CODE_LIFETIME,
        )
    }

    pub fn with_limits(
        folder: &Path,
        build: Build,
        doorway: Doorway,
        pre_auth_deadline: Duration,
        code_lifetime: Duration,
    ) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let cert = Certificate::load_or_create(folder)?;
        let tls_config = cert.server_config()?;
        let config_path = folder.join("remote.json");
        let persisted: PersistedRemote = fs::read(&config_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let saved_seen = persisted
            .devices
            .iter()
            .filter_map(|d| Some((d.id, d.last_seen?)))
            .collect();
        let door = Arc::new(Door {
            folder: folder.to_owned(),
            build,
            doorway,
            cert,
            tls_config,
            pre_auth_deadline,
            code_lifetime,
            trying: AtomicUsize::new(0),
            state: Mutex::new(DoorState {
                persisted,
                saved_seen,
                pairing: None,
                listener: None,
                active_carriers: BTreeMap::new(),
                next_conn_id: 1,
                failures: VecDeque::new(),
            }),
        });
        if lock(&door.state).persisted.enabled {
            door.restart_listener().map_err(io::Error::other)?;
        }
        Ok(Self(Arc::new(DoorOwner(door))))
    }

    pub fn status(&self) -> RemoteStatus {
        let mut state = lock(&self.0.state);
        self.0.build_status(&mut state)
    }

    pub fn change(&self, change: RemoteChange) -> Result<RemoteStatus, Refused> {
        let mut need_restart = false;
        let mut hang_up_all = false;
        let mut hang_up_device = None;
        {
            let mut state = lock(&self.0.state);
            match change {
                RemoteChange::SetEnabled(enabled) => {
                    if state.persisted.enabled != enabled {
                        state.persisted.enabled = enabled;
                        need_restart = true;
                        if !enabled {
                            state.pairing = None;
                            hang_up_all = true;
                        }
                    }
                }
                RemoteChange::SetTls(tls) => {
                    if state.persisted.tls != tls {
                        state.persisted.tls = tls;
                        state.pairing = None;
                        hang_up_all = true;
                        need_restart = state.persisted.enabled;
                    }
                }
                RemoteChange::SetPort(port) => {
                    if state.persisted.port != port {
                        state.persisted.port = port;
                        state.pairing = None;
                        hang_up_all = true;
                        need_restart = state.persisted.enabled;
                    }
                }
                RemoteChange::SetPublicAddress(addr) => {
                    let trimmed = addr.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty());
                    state.persisted.public_address = trimmed;
                    state.pairing = None;
                }
                RemoteChange::SetServiceName(name) => {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        state.persisted.service_name = trimmed.to_owned();
                    }
                }
                RemoteChange::PairDevice { address } => {
                    let offer = self.0.mint_code(&state, address)?;
                    state.pairing = Some(offer);
                }
                RemoteChange::CancelPairing => {
                    state.pairing = None;
                }
                RemoteChange::TurnAway(device_id) => {
                    state.persisted.devices.retain(|d| d.id != device_id);
                    hang_up_device = Some(device_id);
                }
            }
            self.0.save(&state.persisted)?;
        }

        if let Some(device_id) = hang_up_device {
            self.0.disconnect_device(device_id);
        }
        if hang_up_all {
            self.0.disconnect_all();
        }
        if need_restart {
            self.0
                .restart_listener()
                .map_err(|e| Refused::Unreadable(e.to_string()))?;
        }
        Ok(self.status())
    }
}

impl Door {
    fn save(&self, persisted: &PersistedRemote) -> Result<(), Refused> {
        let bytes =
            serde_json::to_vec_pretty(persisted).map_err(|e| Refused::NotWritten(e.to_string()))?;
        write_private(&self.folder.join("remote.json"), &bytes)
            .map_err(|e| Refused::NotWritten(e.to_string()))
    }

    fn build_status(&self, state: &mut DoorState) -> RemoteStatus {
        if state
            .pairing
            .as_ref()
            .is_some_and(|p| Instant::now() >= p.deadline)
        {
            state.pairing = None;
        }
        let port = state
            .listener
            .as_ref()
            .map_or(state.persisted.port, |l| l.port);
        let addresses = listened_addresses(
            state.persisted.tls,
            port,
            state.persisted.public_address.as_deref(),
        );
        let pairing = state.pairing.as_ref().map(|p| PairingOffer {
            code: p.code.clone(),
            expires_at: p.expires_at,
        });
        let devices = state
            .persisted
            .devices
            .iter()
            .map(|d| PairedDevice {
                id: d.id,
                name: d.name.clone(),
                paired_at: d.paired_at,
                last_seen: d.last_seen,
                connected: state
                    .active_carriers
                    .get(&d.id)
                    .is_some_and(|list| !list.is_empty()),
            })
            .collect();
        RemoteStatus {
            enabled: state.persisted.enabled,
            service_name: state.persisted.service_name.clone(),
            tls: state.persisted.tls,
            port,
            public_address: state.persisted.public_address.clone(),
            addresses,
            fingerprint: self.cert.fingerprint_hex(),
            pairing,
            devices,
        }
    }

    fn mint_code(
        &self,
        state: &DoorState,
        explicit_address: Option<String>,
    ) -> Result<ActivePairing, Refused> {
        let port = state
            .listener
            .as_ref()
            .map_or(state.persisted.port, |l| l.port);
        let candidates = listened_addresses(
            state.persisted.tls,
            port,
            state.persisted.public_address.as_deref(),
        );
        let chosen = explicit_address
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty())
            .or_else(|| state.persisted.public_address.clone())
            .or_else(|| candidates.into_iter().next())
            .unwrap_or_else(|| format!("127.0.0.1:{port}"));
        let address = match state.persisted.tls {
            RemoteTls::Proxy if !chosen.starts_with("ws://") && !chosen.starts_with("wss://") => {
                format!("ws://{chosen}")
            }
            _ => chosen,
        };
        let mut secret_bytes = [0_u8; 16];
        SystemRandom::new()
            .fill(&mut secret_bytes)
            .map_err(|_| Refused::Unreadable("cannot draw pairing secret".into()))?;
        let secret = hex_encode(&secret_bytes);
        let secret_hash = sha256(secret.as_bytes());
        let payload = CodePayload {
            a: address,
            f: (state.persisted.tls == RemoteTls::Own).then(|| self.cert.fingerprint_hex()),
            s: secret,
        };
        let encoded = URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(&payload).map_err(|e| Refused::NotWritten(e.to_string()))?);
        let code = format!("{CODE_PREFIX}{encoded}");
        let lifetime_secs = self.code_lifetime.as_secs().max(1) as i64;
        let expires_at = Timestamp::now() + SignedDuration::from_secs(lifetime_secs);
        Ok(ActivePairing {
            code,
            secret_hash,
            expires_at,
            deadline: Instant::now() + self.code_lifetime,
        })
    }

    fn stop_listener(&self) {
        let old = lock(&self.state).listener.take();
        if let Some(mut old) = old {
            old.stop.store(true, Relaxed);
            let _ = TcpStream::connect_timeout(&old.poke_addr, Duration::from_millis(50));
            if let Some(join) = old.join.take() {
                let _ = join.join();
            }
        }
    }

    fn restart_listener(self: &Arc<Self>) -> io::Result<()> {
        self.stop_listener();
        let (enabled, tls, wanted_port) = {
            let state = lock(&self.state);
            (
                state.persisted.enabled,
                state.persisted.tls,
                state.persisted.port,
            )
        };
        if !enabled {
            return Ok(());
        }
        // Proxy mode NEVER binds non-loopback addresses.
        let listener = match tls {
            RemoteTls::Proxy => TcpListener::bind(("127.0.0.1", wanted_port))?,
            RemoteTls::Own => TcpListener::bind(("::", wanted_port))
                .or_else(|_| TcpListener::bind(("0.0.0.0", wanted_port)))?,
        };
        let local = listener.local_addr()?;
        let bound_port = local.port();
        let poke_addr = match local.ip().is_ipv6() {
            true => SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), bound_port),
            false => SocketAddr::from(([127, 0, 0, 1], bound_port)),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let door = self.clone();
        let stop_loop = stop.clone();
        let join = thread::Builder::new()
            .name("remote-door".into())
            .spawn(move || door.accept_loop(listener, tls, stop_loop))?;
        let mut state = lock(&self.state);
        if state.persisted.port == 0 {
            state.persisted.port = bound_port;
            let _ = self.save(&state.persisted);
        }
        state.listener = Some(ListenerHandle {
            port: bound_port,
            stop,
            poke_addr,
            join: Some(join),
        });
        Ok(())
    }

    fn accept_loop(self: Arc<Self>, listener: TcpListener, tls: RemoteTls, stop: Arc<AtomicBool>) {
        for incoming in listener.incoming() {
            if stop.load(Relaxed) {
                break;
            }
            let Ok(stream) = incoming else {
                thread::sleep(Duration::from_millis(50));
                continue;
            };
            if stop.load(Relaxed) {
                break;
            }
            // Cap concurrent unauthenticated handshakes so floods cannot exhaust threads or files.
            if self.trying.fetch_add(1, Relaxed) >= MAX_TRYING {
                self.trying.fetch_sub(1, Relaxed);
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            let door = self.clone();
            let spawned = thread::Builder::new()
                .name("remote-caller".into())
                .spawn(move || door.handle_connection(stream, tls));
            if spawned.is_err() {
                self.trying.fetch_sub(1, Relaxed);
            }
        }
    }

    fn handle_connection(&self, stream: TcpStream, tls: RemoteTls) {
        let mut trying_guard = Some(TryingGuard(&self.trying));
        let deadline = Instant::now() + self.pre_auth_deadline;
        let raw: io::Result<Box<dyn Carrier>> = match tls {
            RemoteTls::Own => establish_tls_server(stream, &self.tls_config, deadline)
                .map(|tls| Box::new(tls) as Box<dyn Carrier>),
            RemoteTls::Proxy => {
                // Fail-closed loopback check: refuse unless peer_addr is a known loopback IP.
                if !stream.peer_addr().is_ok_and(|a| a.ip().is_loopback()) {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                let _ = stream.set_nodelay(true);
                Ok(Box::new(stream))
            }
        };
        let Ok(raw) = raw else {
            return;
        };
        let pre_auth = Arc::new(PreAuthCarrier::with_deadline(raw, deadline));
        let carrier: Arc<dyn Carrier> = pre_auth.clone();
        let Ok((voice, mut frames)) = frames::open(carrier.clone(), Role::Server) else {
            carrier.hang_up();
            return;
        };
        let mut nonce = [0_u8; 32];
        if SystemRandom::new().fill(&mut nonce).is_err() {
            carrier.hang_up();
            return;
        }
        if say_frame(&voice, &Challenge { nonce }).is_err() {
            carrier.hang_up();
            return;
        }
        let Ok(knock) = hear::<Knock>(&mut frames) else {
            carrier.hang_up();
            return;
        };
        let (Knock::Pair {
            build, protocol, ..
        }
        | Knock::Device {
            build, protocol, ..
        }) = &knock;
        let is_understood = understands(build, *protocol, &self.build);
        let expected_fp = match tls {
            RemoteTls::Own => Some(&self.cert.fingerprint),
            RemoteTls::Proxy => None,
        };
        let auth = self.verify_knock(knock, &nonce, expected_fp, &carrier);
        drop(trying_guard.take());
        let (device_id, conn_id, welcome) = match auth {
            Ok((device_id, conn_id, service_name)) => (
                device_id,
                conn_id,
                Welcome::Admitted {
                    device_id,
                    service_name,
                    version: self.build.version().to_owned(),
                    build: self.build.clone(),
                    data_folder: Some(self.folder.parent().unwrap_or(&self.folder).to_path_buf()),
                    protocol: Some(PROTOCOL),
                },
            ),
            Err(refusal) => {
                let _ = say_frame(&voice, &Welcome::Refused(refusal));
                carrier.hang_up();
                return;
            }
        };
        pre_auth.admit();
        // The welcome says to whoever does not understand more which version is needed.
        if say_frame(&voice, &welcome).is_ok() && is_understood {
            let _ = self
                .doorway
                .serve_authenticated(carrier.clone(), voice, frames);
        }
        self.unregister_carrier(device_id, conn_id);
        carrier.hang_up();
    }

    fn verify_knock(
        &self,
        knock: Knock,
        nonce: &[u8; 32],
        cert_fp: Option<&[u8; 32]>,
        carrier: &Arc<dyn Carrier>,
    ) -> Result<(DeviceId, u64, String), RemoteRefusal> {
        let now_instant = Instant::now();
        let mut state = lock(&self.state);
        if !state.persisted.enabled {
            return Err(RemoteRefusal::TurnedAway);
        }
        while state
            .failures
            .front()
            .is_some_and(|t| now_instant.saturating_duration_since(*t) > FAILURE_WINDOW)
        {
            state.failures.pop_front();
        }
        if state.failures.len() >= MAX_FAILURES {
            return Err(RemoteRefusal::TooManyAttempts);
        }

        match knock {
            Knock::Pair {
                secret,
                device_name,
                public_key,
                signature,
                ..
            } => {
                let valid_code = state.pairing.as_ref().is_some_and(|offer| {
                    now_instant < offer.deadline
                        && bool::from(sha256(secret.as_bytes()).ct_eq(&offer.secret_hash))
                });
                let transcript = auth_transcript(b"pair", nonce, &public_key, cert_fp);
                let valid_sig = UnparsedPublicKey::new(&ED25519, public_key)
                    .verify(&transcript, &signature)
                    .is_ok();
                if !valid_code || !valid_sig {
                    state.failures.push_back(now_instant);
                    if state.failures.len() >= MAX_FAILURES {
                        return Err(RemoteRefusal::TooManyAttempts);
                    }
                    return Err(RemoteRefusal::CodeRejected);
                }
                // Single-use: consume the pairing code atomically.
                state.pairing = None;
                let now_ts = Timestamp::now();
                let device_id = DeviceId::from(Uuid::new_v4());
                let clean_name = sanitize_name(&device_name);
                state.persisted.devices.push(StoredDevice {
                    id: device_id,
                    name: clean_name,
                    public_key,
                    paired_at: now_ts,
                    last_seen: Some(now_ts),
                });
                state.saved_seen.insert(device_id, now_ts);
                let _ = self.save(&state.persisted);
                let conn_id = register_carrier(&mut state, device_id, carrier.clone());
                Ok((device_id, conn_id, state.persisted.service_name.clone()))
            }
            Knock::Device {
                device_id,
                signature,
                ..
            } => {
                let Some(device) = state
                    .persisted
                    .devices
                    .iter_mut()
                    .find(|d| d.id == device_id)
                else {
                    state.failures.push_back(now_instant);
                    return Err(RemoteRefusal::TurnedAway);
                };
                let transcript = auth_transcript(b"device", nonce, &device.public_key, cert_fp);
                if UnparsedPublicKey::new(&ED25519, device.public_key)
                    .verify(&transcript, &signature)
                    .is_err()
                {
                    state.failures.push_back(now_instant);
                    return Err(RemoteRefusal::TurnedAway);
                }
                let now_ts = Timestamp::now();
                device.last_seen = Some(now_ts);
                let due = state
                    .saved_seen
                    .get(&device_id)
                    .is_none_or(|saved| now_ts.duration_since(*saved) >= LAST_SEEN_SAVE_INTERVAL);
                if due {
                    state.saved_seen.insert(device_id, now_ts);
                    let _ = self.save(&state.persisted);
                }
                let service_name = state.persisted.service_name.clone();
                let conn_id = register_carrier(&mut state, device_id, carrier.clone());
                Ok((device_id, conn_id, service_name))
            }
        }
    }

    fn unregister_carrier(&self, device_id: DeviceId, conn_id: u64) {
        let mut state = lock(&self.state);
        if let Some(list) = state.active_carriers.get_mut(&device_id) {
            list.retain(|(id, _)| *id != conn_id);
            if list.is_empty() {
                state.active_carriers.remove(&device_id);
            }
        }
    }

    fn disconnect_device(&self, device_id: DeviceId) {
        let removed = lock(&self.state).active_carriers.remove(&device_id);
        if let Some(list) = removed {
            for (_, carrier) in list {
                carrier.hang_up();
            }
        }
    }

    fn disconnect_all(&self) {
        let all = std::mem::take(&mut lock(&self.state).active_carriers);
        for (_, list) in all {
            for (_, carrier) in list {
                carrier.hang_up();
            }
        }
    }
}

fn register_carrier(state: &mut DoorState, device_id: DeviceId, carrier: Arc<dyn Carrier>) -> u64 {
    let conn_id = state.next_conn_id;
    state.next_conn_id += 1;
    state
        .active_carriers
        .entry(device_id)
        .or_default()
        .push((conn_id, carrier));
    conn_id
}

struct TryingGuard<'a>(&'a AtomicUsize);

impl Drop for TryingGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut options = OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    #[cfg(unix)]
    fs::set_permissions(&tmp, Permissions::from_mode(0o600))?;
    fs::rename(&tmp, path)
}

fn default_service_name() -> String {
    fs::read_to_string("/etc/hostname")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .map(|s| sanitize_name(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mia".into())
}

/// Discovers local interface addresses without spawning subprocesses or unsafe code.
fn listened_addresses(tls: RemoteTls, port: u16, public_address: Option<&str>) -> Vec<String> {
    if let Some(public) = public_address.map(str::trim).filter(|s| !s.is_empty()) {
        return vec![public.to_owned()];
    }
    if tls == RemoteTls::Proxy {
        return vec![format!("127.0.0.1:{port}")];
    }
    let mut addrs = Vec::new();
    if let Ok(trie) = fs::read_to_string("/proc/net/fib_trie") {
        let mut prev = "";
        for line in trie.lines() {
            let trimmed = line.trim();
            if trimmed == "/32 host LOCAL"
                && let Some(ip_str) = prev.strip_prefix("|-- ")
                && !ip_str.starts_with("127.")
                && !addrs.iter().any(|a: &String| a.starts_with(ip_str))
            {
                addrs.push(format!("{ip_str}:{port}"));
            }
            prev = trimmed;
        }
    }
    if let Ok(inet6) = fs::read_to_string("/proc/net/if_inet6") {
        for line in inet6.lines() {
            let mut parts = line.split_whitespace();
            let (Some(hex), _, _, Some(scope)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            // Scope 00 is global unicast.
            if scope == "00"
                && hex.len() == 32
                && let Ok(bits) = u128::from_str_radix(hex, 16)
            {
                let ip = Ipv6Addr::from(bits);
                let formatted = format!("[{ip}]:{port}");
                if !addrs.contains(&formatted) {
                    addrs.push(formatted);
                }
            }
        }
    }
    if addrs.is_empty() {
        addrs.push(format!("127.0.0.1:{port}"));
    }
    addrs
}
