//! Reaching a service from another computer: TLS with mia's own certificate or a local proxy,
//! one-time pairing codes, per-device Ed25519 keys, and pre-authentication limits.

use std::{
    collections::{BTreeMap, VecDeque},
    fs::{self, OpenOptions, Permissions},
    io::{self, Read, Write},
    net::{IpAddr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs as _},
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::{SignedDuration, Timestamp};
use mia_domain::{
    DeviceId, PairedDevice, PairingOffer, Refused, RemoteChange, RemoteLine, RemoteStatus,
    RemoteTls, Secret,
};
use mia_keyring::{Keyring, Place};
use ring::{
    digest::{SHA256, digest},
    rand::{SecureRandom as _, SystemRandom},
    signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey},
};
use rustls::{
    ClientConfig, ClientConnection, Connection, DigitallySignedStruct, Error as TlsError,
    RootCertStore, ServerConfig, ServerConnection, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{aws_lc_rs::default_provider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use subtle::ConstantTimeEq as _;
use tungstenite::protocol::Role;
use uuid::Uuid;

use crate::{
    Build, Called, Caller, Carrier, Doorway, Reply, Service,
    frames::{self, Frame, Frames, Voice},
    meeting::{caller_from_parts, hear},
    service::DialError,
};

const DEFAULT_PORT: u16 = 7443;
const DEFAULT_PRE_AUTH_DEADLINE: Duration = Duration::from_secs(5);
const DEFAULT_CODE_LIFETIME: Duration = Duration::from_secs(600);
const MAX_TRYING: usize = 8;
const MAX_FAILURES: usize = 5;
const FAILURE_WINDOW: Duration = Duration::from_secs(10);
const LAST_SEEN_SAVE_INTERVAL: SignedDuration = SignedDuration::from_secs(60);
const CODE_PREFIX: &str = "mia1-";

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

#[derive(Debug)]
struct PinnedCertVerifier {
    fingerprint: [u8; 32],
}

impl ServerCertVerifier for PinnedCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let actual = sha256(end_entity.as_ref());
        if !bool::from(actual.ct_eq(&self.fingerprint)) {
            return Err(TlsError::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer,
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Maximum cumulative bytes read from a remote caller before authentication succeeds.
const MAX_PRE_AUTH_BYTES: usize = 16 * 1024;

/// Full-duplex TLS carrier where blocking socket reads never hold the TLS state lock.
struct TlsCarrier {
    reader_tcp: TcpStream,
    writer_tcp: Mutex<TcpStream>,
    tls: Mutex<Connection>,
    paired: AtomicBool,
    pre_auth_read: AtomicUsize,
    deadline: Mutex<Option<Instant>>,
}

impl TlsCarrier {
    fn establish(
        mut stream: TcpStream,
        mut connection: Connection,
        deadline: Instant,
    ) -> io::Result<Arc<Self>> {
        let _ = stream.set_nodelay(true);
        while connection.is_handshaking() {
            apply_deadline(&stream, Some(deadline))?;
            connection.complete_io(&mut stream)?;
        }
        let writer_tcp = stream.try_clone()?;
        Ok(Arc::new(Self {
            reader_tcp: stream,
            writer_tcp: Mutex::new(writer_tcp),
            tls: Mutex::new(connection),
            paired: AtomicBool::new(false),
            pre_auth_read: AtomicUsize::new(0),
            deadline: Mutex::new(Some(deadline)),
        }))
    }

    fn mark_paired(&self) {
        self.paired.store(true, Relaxed);
        *lock(&self.deadline) = None;
    }

    fn flush_tls_writes(&self, tls: &mut Connection) -> io::Result<()> {
        if !tls.wants_write() {
            return Ok(());
        }
        let mut out = Vec::new();
        while tls.wants_write() {
            tls.write_tls(&mut out)?;
        }
        let mut writer = lock(&self.writer_tcp);
        apply_deadline(&writer, *lock(&self.deadline))?;
        writer.write_all(&out)
    }
}

impl Carrier for TlsCarrier {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        loop {
            {
                let mut tls = lock(&self.tls);
                match tls.reader().read(into) {
                    Ok(n) => {
                        if !self.paired.load(Relaxed)
                            && self.pre_auth_read.fetch_add(n, Relaxed).saturating_add(n)
                                > MAX_PRE_AUTH_BYTES
                        {
                            self.hang_up();
                            return Err(io::ErrorKind::InvalidData.into());
                        }
                        return Ok(n);
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                    Err(err) => return Err(err),
                }
            }
            apply_deadline(&self.reader_tcp, *lock(&self.deadline))?;
            let mut cipher = [0_u8; 16 * 1024];
            let n = Read::read(&mut &self.reader_tcp, &mut cipher)?;
            if n == 0 {
                return Ok(0);
            }
            let mut tls = lock(&self.tls);
            let mut slice = &cipher[..n];
            while !slice.is_empty() {
                let taken = tls.read_tls(&mut slice)?;
                if taken == 0 {
                    break;
                }
                tls.process_new_packets()
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            }
            self.flush_tls_writes(&mut tls)?;
        }
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        let mut out = Vec::new();
        let written = {
            let mut tls = lock(&self.tls);
            let n = tls.writer().write(bytes)?;
            while tls.wants_write() {
                tls.write_tls(&mut out)?;
            }
            n
        };
        if !out.is_empty() {
            let mut writer = lock(&self.writer_tcp);
            apply_deadline(&writer, *lock(&self.deadline))?;
            writer.write_all(&out)?;
        }
        Ok(written)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        if lock(&self.deadline).is_some() {
            return Ok(());
        }
        self.reader_tcp.set_read_timeout(Some(reading))?;
        lock(&self.writer_tcp).set_write_timeout(writing)
    }

    fn hang_up(&self) {
        let _ = self.reader_tcp.shutdown(Shutdown::Both);
    }

    fn is_here(&self) -> bool {
        false
    }

    fn is_paired_and_encrypted(&self) -> bool {
        self.paired.load(Relaxed)
    }
}

/// Plain TCP carrier used only on loopback (`127.0.0.1` / `::1`) behind the user's own proxy or
/// tunnel. Still requires full Ed25519 device authentication.
struct TcpCarrier {
    stream: TcpStream,
    paired: AtomicBool,
    pre_auth_read: AtomicUsize,
    deadline: Mutex<Option<Instant>>,
}

impl TcpCarrier {
    fn new(stream: TcpStream, deadline: Instant) -> io::Result<Arc<Self>> {
        let _ = stream.set_nodelay(true);
        Ok(Arc::new(Self {
            stream,
            paired: AtomicBool::new(false),
            pre_auth_read: AtomicUsize::new(0),
            deadline: Mutex::new(Some(deadline)),
        }))
    }

    fn mark_paired(&self) {
        self.paired.store(true, Relaxed);
        *lock(&self.deadline) = None;
    }
}

impl Carrier for TcpCarrier {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        apply_deadline(&self.stream, *lock(&self.deadline))?;
        let n = Read::read(&mut &self.stream, into)?;
        if !self.paired.load(Relaxed)
            && self.pre_auth_read.fetch_add(n, Relaxed).saturating_add(n) > MAX_PRE_AUTH_BYTES
        {
            self.hang_up();
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(n)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        apply_deadline(&self.stream, *lock(&self.deadline))?;
        Write::write(&mut &self.stream, bytes)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        if lock(&self.deadline).is_some() {
            return Ok(());
        }
        self.stream.set_read_timeout(Some(reading))?;
        self.stream.set_write_timeout(writing)
    }

    fn hang_up(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    fn is_here(&self) -> bool {
        false
    }

    fn is_paired_and_encrypted(&self) -> bool {
        self.paired.load(Relaxed)
    }
}

enum RemoteCarrier {
    Tls(Arc<TlsCarrier>),
    Tcp(Arc<TcpCarrier>),
}

impl RemoteCarrier {
    fn as_carrier(&self) -> Arc<dyn Carrier> {
        match self {
            Self::Tls(c) => c.clone(),
            Self::Tcp(c) => c.clone(),
        }
    }

    fn mark_paired(&self) {
        match self {
            Self::Tls(c) => c.mark_paired(),
            Self::Tcp(c) => c.mark_paired(),
        }
    }
}

fn apply_deadline(stream: &TcpStream, deadline: Option<Instant>) -> io::Result<()> {
    let Some(deadline) = deadline else {
        return Ok(());
    };
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(left))?;
    stream.set_write_timeout(Some(left))
}

/// Opens a full-duplex TLS connection as the service.
pub fn tls_server(
    stream: TcpStream,
    cert: &Certificate,
    timeout: Duration,
) -> io::Result<Arc<dyn Carrier>> {
    let carrier = establish_tls_server(stream, &cert.server_config()?, Instant::now() + timeout)?;
    carrier.mark_paired();
    Ok(carrier)
}

fn establish_tls_server(
    stream: TcpStream,
    config: &Arc<ServerConfig>,
    deadline: Instant,
) -> io::Result<Arc<TlsCarrier>> {
    let conn = ServerConnection::new(config.clone())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    TlsCarrier::establish(stream, Connection::Server(conn), deadline)
}

/// Opens a full-duplex TLS connection as a paired device, accepting only `fingerprint`.
pub fn tls_client(
    stream: TcpStream,
    fingerprint: [u8; 32],
    timeout: Duration,
) -> io::Result<Arc<dyn Carrier>> {
    let carrier = establish_tls_pinned(stream, fingerprint, Instant::now() + timeout)?;
    carrier.mark_paired();
    Ok(carrier)
}

fn establish_tls_pinned(
    stream: TcpStream,
    fingerprint: [u8; 32],
    deadline: Instant,
) -> io::Result<Arc<TlsCarrier>> {
    let verifier = Arc::new(PinnedCertVerifier { fingerprint });
    let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    let name = ServerName::try_from("mia").expect("valid DNS name");
    let conn = ClientConnection::new(Arc::new(config), name)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    TlsCarrier::establish(stream, Connection::Client(conn), deadline)
}

fn establish_tls_webpki(
    stream: TcpStream,
    host: &str,
    deadline: Instant,
) -> io::Result<Arc<TlsCarrier>> {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.into(),
    };
    let config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(host.to_owned())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid server name"))?;
    let conn = ClientConnection::new(Arc::new(config), name)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    TlsCarrier::establish(stream, Connection::Client(conn), deadline)
}

#[derive(Serialize, Deserialize)]
struct Challenge {
    nonce: [u8; 32],
}

#[derive(Serialize, Deserialize)]
enum Knock {
    Pair {
        secret: String,
        device_name: String,
        public_key: [u8; 32],
        signature: Vec<u8>,
        build: Build,
    },
    Device {
        device_id: DeviceId,
        signature: Vec<u8>,
        build: Build,
    },
}

#[derive(Serialize, Deserialize)]
enum Welcome {
    Admitted {
        device_id: DeviceId,
        service_name: String,
        version: String,
        build: Build,
        #[serde(default, with = "mia_domain::any_path::option")]
        data_folder: Option<PathBuf>,
    },
    Refused(RemoteRefusal),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum RemoteRefusal {
    CodeRejected,
    TurnedAway,
    TooManyAttempts,
}

#[derive(Serialize, Deserialize)]
struct CodePayload {
    a: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    f: Option<String>,
    s: String,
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
        let remote_carrier = match tls {
            RemoteTls::Own => {
                establish_tls_server(stream, &self.tls_config, deadline).map(RemoteCarrier::Tls)
            }
            RemoteTls::Proxy => {
                // Fail-closed loopback check: refuse unless peer_addr is a known loopback IP.
                if !stream.peer_addr().is_ok_and(|a| a.ip().is_loopback()) {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                TcpCarrier::new(stream, deadline).map(RemoteCarrier::Tcp)
            }
        };
        let Ok(remote_carrier) = remote_carrier else {
            return;
        };
        let carrier = remote_carrier.as_carrier();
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
        let expected_fp = match tls {
            RemoteTls::Own => Some(&self.cert.fingerprint),
            RemoteTls::Proxy => None,
        };
        let auth = self.verify_knock(knock, &nonce, expected_fp, &carrier);
        drop(trying_guard.take());
        let (device_id, conn_id, client_build, welcome) = match auth {
            Ok((device_id, conn_id, client_build, service_name)) => (
                device_id,
                conn_id,
                client_build,
                Welcome::Admitted {
                    device_id,
                    service_name,
                    version: self.build.version().to_owned(),
                    build: self.build.clone(),
                    data_folder: Some(self.folder.parent().unwrap_or(&self.folder).to_path_buf()),
                },
            ),
            Err(refusal) => {
                let _ = say_frame(&voice, &Welcome::Refused(refusal));
                carrier.hang_up();
                return;
            }
        };
        remote_carrier.mark_paired();
        if say_frame(&voice, &welcome).is_err() {
            self.unregister_carrier(device_id, conn_id);
            carrier.hang_up();
            return;
        }
        let _ = self
            .doorway
            .serve_authenticated(carrier.clone(), client_build, voice, frames);
        self.unregister_carrier(device_id, conn_id);
        carrier.hang_up();
    }

    fn verify_knock(
        &self,
        knock: Knock,
        nonce: &[u8; 32],
        cert_fp: Option<&[u8; 32]>,
        carrier: &Arc<dyn Carrier>,
    ) -> Result<(DeviceId, u64, Build, String), RemoteRefusal> {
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
                build: client_build,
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
                Ok((
                    device_id,
                    conn_id,
                    client_build,
                    state.persisted.service_name.clone(),
                ))
            }
            Knock::Device {
                device_id,
                signature,
                build: client_build,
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
                Ok((device_id, conn_id, client_build, service_name))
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

/// What a paired computer remembers of the service it connects to. Its private key is in the
/// keyring and not here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTarget {
    pub device_id: DeviceId,
    pub device_name: String,
    pub service_name: String,
    pub address: String,
    pub fingerprint: Option<String>,
    #[serde(default, with = "mia_domain::any_path::option")]
    pub data_folder: Option<PathBuf>,
}

impl StoredTarget {
    pub fn line(&self) -> RemoteLine {
        RemoteLine {
            device_id: self.device_id,
            service_name: self.service_name.clone(),
            address: self.address.clone(),
        }
    }
}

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
        "the other computer runs mia {service_version}, and this computer has {window_version}"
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
    fn is_fatal(&self) -> bool {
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

pub fn pair_device(
    code: &str,
    device_name: &str,
    keyring: &dyn Keyring,
    build: &Build,
) -> Result<(StoredTarget, Caller), ConnectError> {
    let payload = decode_code(code)?;
    let pinned_fp = match &payload.f {
        Some(hex) => Some(decode_fingerprint(hex).ok_or(ConnectError::InvalidCode)?),
        None => None,
    };
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| ConnectError::Keyring("cannot generate device key".into()))?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| ConnectError::Keyring("invalid device key".into()))?;
    let public_key: [u8; 32] = pair
        .public_key()
        .as_ref()
        .try_into()
        .map_err(|_| ConnectError::Keyring("invalid public key length".into()))?;

    let (remote_carrier, voice, mut frames) = dial_transport(&payload.a, pinned_fp.as_ref())?;
    let Challenge { nonce } = hear(&mut frames).map_err(io_to_connect)?;
    let transcript = auth_transcript(b"pair", &nonce, &public_key, pinned_fp.as_ref());
    let sig = pair.sign(&transcript);
    let knock = Knock::Pair {
        secret: payload.s,
        device_name: sanitize_name(device_name),
        public_key,
        signature: sig.as_ref().to_vec(),
        build: build.clone(),
    };
    say_frame(&voice, &knock).map_err(io_to_connect)?;
    let welcome: Welcome = hear(&mut frames).map_err(io_to_connect)?;
    match welcome {
        Welcome::Refused(why) => {
            voice.hang_up();
            Err(map_refusal(why))
        }
        Welcome::Admitted {
            device_id,
            service_name,
            version,
            build: service_build,
            data_folder,
        } => {
            let encoded_key = URL_SAFE_NO_PAD.encode(pkcs8.as_ref());
            let place = Place::device_key(device_id, &service_name);
            keyring
                .store(&place, &Secret::new(encoded_key))
                .map_err(|e| ConnectError::Keyring(e.0))?;
            if service_build.version() != build.version() {
                voice.hang_up();
                return Err(ConnectError::VersionMismatch {
                    service_version: version,
                    window_version: build.version().to_owned(),
                });
            }
            remote_carrier.mark_paired();
            let target = StoredTarget {
                device_id,
                device_name: sanitize_name(device_name),
                service_name,
                address: payload.a,
                fingerprint: payload.f,
                data_folder,
            };
            Ok((target, caller_from_parts(service_build, voice, frames)))
        }
    }
}

pub fn call_remote(
    target: &StoredTarget,
    keyring: &dyn Keyring,
    build: &Build,
) -> Result<Caller, ConnectError> {
    let pinned_fp = match &target.fingerprint {
        Some(hex) => Some(decode_fingerprint(hex).ok_or(ConnectError::InvalidCode)?),
        None => None,
    };
    let place = Place::device_key(target.device_id, &target.service_name);
    let stored = keyring
        .find(&place)
        .map_err(|e| ConnectError::Keyring(e.0))?
        .ok_or_else(|| ConnectError::Keyring("device key is missing from the keyring".into()))?;
    let pkcs8 = URL_SAFE_NO_PAD
        .decode(stored.expose())
        .map_err(|_| ConnectError::Keyring("stored device key is unreadable".into()))?;
    let pair = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| ConnectError::Keyring("stored device key is invalid".into()))?;
    let public_key: [u8; 32] = pair
        .public_key()
        .as_ref()
        .try_into()
        .map_err(|_| ConnectError::Keyring("invalid public key length".into()))?;

    let (remote_carrier, voice, mut frames) = dial_transport(&target.address, pinned_fp.as_ref())?;
    let Challenge { nonce } = hear(&mut frames).map_err(io_to_connect)?;
    let transcript = auth_transcript(b"device", &nonce, &public_key, pinned_fp.as_ref());
    let sig = pair.sign(&transcript);
    let knock = Knock::Device {
        device_id: target.device_id,
        signature: sig.as_ref().to_vec(),
        build: build.clone(),
    };
    say_frame(&voice, &knock).map_err(io_to_connect)?;
    let welcome: Welcome = hear(&mut frames).map_err(io_to_connect)?;
    match welcome {
        Welcome::Refused(why) => {
            voice.hang_up();
            Err(map_refusal(why))
        }
        Welcome::Admitted {
            version,
            build: service_build,
            ..
        } => {
            if service_build.version() != build.version() {
                voice.hang_up();
                return Err(ConnectError::VersionMismatch {
                    service_version: version,
                    window_version: build.version().to_owned(),
                });
            }
            remote_carrier.mark_paired();
            Ok(caller_from_parts(service_build, voice, frames))
        }
    }
}

pub fn open_remote_window(
    target: StoredTarget,
    keyring: Arc<dyn Keyring>,
    build: Build,
    hear: impl Fn(Value, Reply) + Send + 'static,
) -> Result<Service, ConnectError> {
    let initial = call_remote(&target, &*keyring, &build);
    let (page_target, page_keyring, page_build) = (target.clone(), keyring.clone(), build.clone());
    let dial_page = Box::new(move || {
        call_remote(&page_target, &*page_keyring, &page_build)
            .map_err(|e| io::Error::new(io::ErrorKind::ConnectionRefused, e.to_string()))
    });
    let reconnect = Box::new(
        move |_line: &_| match call_remote(&target, &*keyring, &build) {
            Ok(caller) => Ok(Called::Service(caller)),
            Err(err) if err.is_fatal() => Err(DialError::Fatal(err.to_string())),
            Err(_) => Err(DialError::Transient),
        },
    );
    match initial {
        Ok(caller) => Service::open_remote(caller, dial_page, reconnect, hear)
            .map_err(|e| ConnectError::Unreachable(e.to_string())),
        Err(err) => {
            let fatal = err.is_fatal().then(|| err.to_string());
            Service::open_remote_waiting(fatal, dial_page, reconnect, hear)
                .map_err(|e| ConnectError::Unreachable(e.to_string()))
        }
    }
}

enum TransportScheme<'a> {
    PinnedTls { host_port: &'a str, fp: [u8; 32] },
    WebpkiTls { host: String, host_port: String },
    LoopbackPlain { host_port: &'a str },
}

fn parse_transport<'a>(
    address: &'a str,
    pinned_fp: Option<&[u8; 32]>,
) -> Result<TransportScheme<'a>, ConnectError> {
    let address = address.trim();
    if let Some(fp) = pinned_fp {
        let host_port = address
            .strip_prefix("wss://")
            .or_else(|| address.strip_prefix("https://"))
            .unwrap_or(address)
            .split('/')
            .next()
            .unwrap_or(address);
        if address.starts_with("ws://") || address.starts_with("http://") {
            return Err(ConnectError::UnencryptedAddress);
        }
        return Ok(TransportScheme::PinnedTls { host_port, fp: *fp });
    }
    if let Some(rest) = address
        .strip_prefix("wss://")
        .or_else(|| address.strip_prefix("https://"))
    {
        let authority = rest.split('/').next().unwrap_or(rest);
        let (host, host_port) = normalize_host_port(authority, 443)?;
        return Ok(TransportScheme::WebpkiTls { host, host_port });
    }
    let plain = address.strip_prefix("ws://").unwrap_or(address);
    let host_port = plain.split('/').next().unwrap_or(plain);
    if !is_loopback_host_port(host_port) {
        return Err(ConnectError::UnencryptedAddress);
    }
    Ok(TransportScheme::LoopbackPlain { host_port })
}

fn dial_transport(
    address: &str,
    pinned_fp: Option<&[u8; 32]>,
) -> Result<(RemoteCarrier, Arc<Voice>, Frames), ConnectError> {
    let scheme = parse_transport(address, pinned_fp)?;
    let deadline = Instant::now() + DEFAULT_PRE_AUTH_DEADLINE;
    let host_port = match &scheme {
        TransportScheme::PinnedTls { host_port, .. } => *host_port,
        TransportScheme::WebpkiTls { host_port, .. } => host_port.as_str(),
        TransportScheme::LoopbackPlain { host_port } => *host_port,
    };
    let sock_addr = host_port
        .to_socket_addrs()
        .map_err(|e| ConnectError::Unreachable(e.to_string()))?
        .next()
        .ok_or_else(|| ConnectError::Unreachable("address resolved to nothing".into()))?;
    if matches!(scheme, TransportScheme::LoopbackPlain { .. }) && !sock_addr.ip().is_loopback() {
        return Err(ConnectError::UnencryptedAddress);
    }
    let stream = TcpStream::connect_timeout(&sock_addr, DEFAULT_PRE_AUTH_DEADLINE)
        .map_err(|e| ConnectError::Unreachable(e.to_string()))?;
    let remote_carrier = match scheme {
        TransportScheme::PinnedTls { fp, .. } => {
            let tls = establish_tls_pinned(stream, fp, deadline).map_err(|e| {
                let msg = e.to_string();
                if msg.contains("UnknownIssuer") || msg.contains("InvalidCertificate") {
                    ConnectError::UntrustedCertificate
                } else {
                    ConnectError::Unreachable(msg)
                }
            })?;
            RemoteCarrier::Tls(tls)
        }
        TransportScheme::WebpkiTls { host, .. } => {
            let tls = establish_tls_webpki(stream, &host, deadline)
                .map_err(|e| ConnectError::UntrustedCertificate.or_unreachable(e))?;
            RemoteCarrier::Tls(tls)
        }
        TransportScheme::LoopbackPlain { .. } => {
            let tcp = TcpCarrier::new(stream, deadline).map_err(io_to_connect)?;
            RemoteCarrier::Tcp(tcp)
        }
    };
    let carrier = remote_carrier.as_carrier();
    let (voice, frames) = frames::open(carrier.clone(), Role::Client).map_err(|e| {
        carrier.hang_up();
        io_to_connect(e)
    })?;
    Ok((remote_carrier, voice, frames))
}

impl ConnectError {
    fn or_unreachable(self, err: io::Error) -> Self {
        let msg = err.to_string();
        if msg.contains("Certificate") || msg.contains("UnknownIssuer") {
            self
        } else {
            Self::Unreachable(msg)
        }
    }
}

fn normalize_host_port(
    authority: &str,
    default_port: u16,
) -> Result<(String, String), ConnectError> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or(ConnectError::InvalidCode)?;
        let host_port = if after.starts_with(':') {
            authority.to_owned()
        } else {
            format!("[{host}]:{default_port}")
        };
        return Ok((host.to_owned(), host_port));
    }
    if let Some((host, _port)) = authority.rsplit_once(':') {
        Ok((host.to_owned(), authority.to_owned()))
    } else {
        Ok((authority.to_owned(), format!("{authority}:{default_port}")))
    }
}

fn is_loopback_host_port(host_port: &str) -> bool {
    if let Some(rest) = host_port.strip_prefix("[::1]:") {
        return rest.parse::<u16>().is_ok();
    }
    if let Some(rest) = host_port.strip_prefix("127.0.0.1:") {
        return rest.parse::<u16>().is_ok();
    }
    false
}

fn decode_code(code: &str) -> Result<CodePayload, ConnectError> {
    let encoded = code
        .trim()
        .strip_prefix(CODE_PREFIX)
        .ok_or(ConnectError::InvalidCode)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| ConnectError::InvalidCode)?;
    let payload: CodePayload =
        serde_json::from_slice(&bytes).map_err(|_| ConnectError::InvalidCode)?;
    if payload.a.trim().is_empty() || payload.s.len() < 16 {
        return Err(ConnectError::InvalidCode);
    }
    Ok(payload)
}

fn decode_fingerprint(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (i, chunk) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let s = std::str::from_utf8(chunk).ok()?;
        out[i] = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

fn auth_transcript(
    role: &[u8],
    nonce: &[u8; 32],
    public_key: &[u8; 32],
    cert_fp: Option<&[u8; 32]>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(112);
    out.extend_from_slice(b"mia-remote-v1:");
    out.extend_from_slice(role);
    out.push(b':');
    out.extend_from_slice(nonce);
    out.extend_from_slice(public_key);
    match cert_fp {
        Some(fp) => {
            out.push(1);
            out.extend_from_slice(fp);
        }
        None => out.push(0),
    }
    out
}

fn map_refusal(refusal: RemoteRefusal) -> ConnectError {
    match refusal {
        RemoteRefusal::CodeRejected => ConnectError::CodeRejected,
        RemoteRefusal::TurnedAway => ConnectError::TurnedAway,
        RemoteRefusal::TooManyAttempts => ConnectError::TooManyAttempts,
    }
}

fn io_to_connect(error: io::Error) -> ConnectError {
    ConnectError::Unreachable(error.to_string())
}

fn say_frame(voice: &Voice, value: &impl Serialize) -> io::Result<()> {
    voice.try_send(&Frame::new(0, value)?)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    digest(&SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 is 32 bytes")
}

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::set_permissions(&tmp, Permissions::from_mode(0o600))?;
    fs::rename(&tmp, path)
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "Computer".into()
    } else {
        cleaned
    }
}

fn default_service_name() -> String {
    fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| sanitize_name(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "mia".into())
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
