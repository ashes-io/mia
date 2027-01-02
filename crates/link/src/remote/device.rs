//! The paired computer's end: it pairs with a code once, and calls with a key of its own from then
//! on.

use std::{
    io,
    net::{TcpStream, ToSocketAddrs as _},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use mia_domain::{ConnectError, DeviceId, RemoteLine, Secret};
use mia_keyring::{Keyring, Place};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair as _},
};
use rustls::{
    ClientConfig, ClientConnection, Connection, DigitallySignedStruct, Error as TlsError,
    RootCertStore, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{aws_lc_rs::default_provider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use subtle::ConstantTimeEq as _;
use tungstenite::protocol::Role;

use super::{
    CODE_PREFIX, Challenge, CodePayload, DEFAULT_PRE_AUTH_DEADLINE, Knock, PROTOCOL,
    PreAuthCarrier, RemoteRefusal, TlsCarrier, Welcome, auth_transcript, sanitize_name, say_frame,
    sha256, understands,
};
use crate::{
    Build, Called, Caller, Carrier, Reply, Service,
    frames::{self, Frames, Voice},
    meeting::{Purpose, caller_from_parts, hear},
    service::DialError,
};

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

/// Opens a full-duplex TLS connection as a paired device, accepting only `fingerprint`.
pub fn tls_client(
    stream: TcpStream,
    fingerprint: [u8; 32],
    timeout: Duration,
) -> io::Result<Arc<dyn Carrier>> {
    let carrier = establish_tls_pinned(stream, fingerprint, Instant::now() + timeout)?;
    Ok(Arc::new(carrier))
}

fn establish_tls_pinned(
    stream: TcpStream,
    fingerprint: [u8; 32],
    deadline: Instant,
) -> io::Result<TlsCarrier> {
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
) -> io::Result<TlsCarrier> {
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

struct Admitted {
    device_id: DeviceId,
    service_name: String,
    data_folder: Option<PathBuf>,
}

pub fn pair_device(
    code: &str,
    device_name: &str,
    keyring: &dyn Keyring,
    build: &Build,
) -> Result<(StoredTarget, Caller), ConnectError> {
    let CodePayload {
        a: address,
        f: fingerprint,
        s: secret,
    } = decode_code(code)?;
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| ConnectError::Keyring("cannot generate device key".into()))?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| ConnectError::Keyring("invalid device key".into()))?;
    let clean_name = sanitize_name(device_name);

    let (admitted, caller) = knock_remote(
        &address,
        fingerprint.as_deref(),
        b"pair",
        &pair,
        build,
        |public_key, signature| Knock::Pair {
            secret,
            device_name: clean_name.clone(),
            public_key,
            signature,
            build: build.clone(),
            protocol: Some(PROTOCOL),
        },
        |admitted| {
            let encoded_key = URL_SAFE_NO_PAD.encode(pkcs8.as_ref());
            let place = Place::device_key(admitted.device_id, &admitted.service_name);
            keyring
                .store(&place, &Secret::new(encoded_key))
                .map_err(|e| ConnectError::Keyring(e.0))?;
            Ok(admitted)
        },
    )?;
    let target = StoredTarget {
        device_id: admitted.device_id,
        device_name: clean_name,
        service_name: admitted.service_name,
        address,
        fingerprint,
        data_folder: admitted.data_folder,
    };
    Ok((target, caller))
}

pub fn call_remote(
    target: &StoredTarget,
    keyring: &dyn Keyring,
    build: &Build,
) -> Result<Caller, ConnectError> {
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

    let ((), caller) = knock_remote(
        &target.address,
        target.fingerprint.as_deref(),
        b"device",
        &pair,
        build,
        |_, signature| Knock::Device {
            device_id: target.device_id,
            signature,
            build: build.clone(),
            protocol: Some(PROTOCOL),
        },
        |_| Ok(()),
    )?;
    Ok(caller)
}

fn knock_remote<T>(
    address: &str,
    fingerprint_hex: Option<&str>,
    role: &[u8],
    pair: &Ed25519KeyPair,
    build: &Build,
    make_knock: impl FnOnce([u8; 32], Vec<u8>) -> Knock,
    on_admitted: impl FnOnce(Admitted) -> Result<T, ConnectError>,
) -> Result<(T, Caller), ConnectError> {
    let pinned_fp = fingerprint_hex
        .map(|hex| decode_fingerprint(hex).ok_or(ConnectError::InvalidCode))
        .transpose()?;
    let public_key: [u8; 32] = pair
        .public_key()
        .as_ref()
        .try_into()
        .map_err(|_| ConnectError::Keyring("invalid public key length".into()))?;

    let (pre_auth, voice, mut frames) = dial_transport(address, pinned_fp.as_ref())?;
    let Challenge { nonce } = hear(&mut frames).map_err(io_to_connect)?;
    let transcript = auth_transcript(role, &nonce, &public_key, pinned_fp.as_ref());
    let sig = pair.sign(&transcript);
    let knock = make_knock(public_key, sig.as_ref().to_vec());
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
            protocol,
        } => {
            let out = on_admitted(Admitted {
                device_id,
                service_name,
                data_folder,
            })
            .inspect_err(|_| voice.hang_up())?;
            if !understands(&service_build, protocol, build) {
                voice.hang_up();
                return Err(ConnectError::VersionMismatch {
                    service_version: version,
                    window_version: build.version().to_owned(),
                });
            }
            pre_auth.admit();
            Ok((out, caller_from_parts(service_build, voice, frames)))
        }
    }
}

/// Opens a window onto the service, which goes on over every break. `hear` gets what the service
/// says to it.
pub fn open_remote_window(
    target: StoredTarget,
    keyring: Arc<dyn Keyring>,
    build: Build,
    hear: impl Fn(Value, Reply) + Send + 'static,
) -> Result<Service, ConnectError> {
    open(target, keyring, build, Purpose::Window, hear)
}

/// Follows what goes on at the service and does there what the user wants, as a window does, but
/// the service takes it for none and asks nothing of it.
pub fn open_remote_control(
    target: StoredTarget,
    keyring: Arc<dyn Keyring>,
    build: Build,
) -> Result<Service, ConnectError> {
    open(target, keyring, build, Purpose::Control, |_, _| {})
}

fn open(
    target: StoredTarget,
    keyring: Arc<dyn Keyring>,
    build: Build,
    purpose: Purpose,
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
            Err(err) if err.is_fatal() => Err(DialError::FatalConnect(err)),
            Err(_) => Err(DialError::Transient),
        },
    );
    match initial {
        Ok(caller) => Service::open_remote(caller, purpose, dial_page, reconnect, hear)
            .map_err(|e| ConnectError::Unreachable(e.to_string())),
        Err(err) => {
            let fatal = err.is_fatal().then_some(err);
            Service::open_remote_waiting(fatal, purpose, dial_page, reconnect, hear)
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

type RemotePreAuth = Arc<PreAuthCarrier<Box<dyn Carrier>>>;

fn dial_transport(
    address: &str,
    pinned_fp: Option<&[u8; 32]>,
) -> Result<(RemotePreAuth, Arc<Voice>, Frames), ConnectError> {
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
    let raw: Box<dyn Carrier> = match scheme {
        TransportScheme::PinnedTls { fp, .. } => {
            let tls = establish_tls_pinned(stream, fp, deadline).map_err(|e| {
                let msg = e.to_string();
                if msg.contains("UnknownIssuer") || msg.contains("InvalidCertificate") {
                    ConnectError::UntrustedCertificate
                } else {
                    ConnectError::Unreachable(msg)
                }
            })?;
            Box::new(tls)
        }
        TransportScheme::WebpkiTls { host, .. } => {
            let tls = establish_tls_webpki(stream, &host, deadline)
                .map_err(|e| tls_or_unreachable(ConnectError::UntrustedCertificate, e))?;
            Box::new(tls)
        }
        TransportScheme::LoopbackPlain { .. } => {
            let _ = stream.set_nodelay(true);
            Box::new(stream)
        }
    };
    let pre_auth = Arc::new(PreAuthCarrier::with_deadline(raw, deadline));
    let carrier: Arc<dyn Carrier> = pre_auth.clone();
    let (voice, frames) = frames::open(carrier.clone(), Role::Client).map_err(|e| {
        carrier.hang_up();
        io_to_connect(e)
    })?;
    Ok((pre_auth, voice, frames))
}

fn tls_or_unreachable(untrusted: ConnectError, err: io::Error) -> ConnectError {
    let msg = err.to_string();
    if msg.contains("Certificate") || msg.contains("UnknownIssuer") {
        untrusted
    } else {
        ConnectError::Unreachable(msg)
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
