//! Reaching a service from another device: TLS with mia's own certificate or a local proxy,
//! one-time pairing codes, per-device Ed25519 keys, and pre-authentication limits.
//!
//! What both ends share is here. Each has a module of its own for the rest.

mod device;
#[cfg(feature = "service")]
mod door;
#[cfg(all(test, feature = "browser"))]
mod recorded;

use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    path::PathBuf,
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub use mia_domain::ConnectError;
use mia_domain::DeviceId;
use ring::digest::{SHA256, digest};
use rustls::Connection;
use serde::{Deserialize, Serialize};

pub use self::device::{
    StoredTarget, call_remote, open_remote_control, open_remote_window, pair_device, tls_client,
};
#[cfg(feature = "service")]
pub use self::door::{Certificate, RemoteDoor, tls_server};
use crate::{
    Build, Carrier,
    frames::{Frame, Voice},
};

const DEFAULT_PRE_AUTH_DEADLINE: Duration = Duration::from_secs(5);
const CODE_PREFIX: &str = "mia1-";

/// What a window and a service on two computers have to have in common, while their versions may
/// differ. It is raised whenever one of them would no longer understand what the other one says.
pub const PROTOCOL: u32 = 1;

/// Whether a mia on another computer understands this one. One that names no protocol is so old
/// that only its own version does.
fn understands(theirs: &Build, protocol: Option<u32>, ours: &Build) -> bool {
    match protocol {
        Some(protocol) => protocol == PROTOCOL,
        None => theirs.version() == ours.version(),
    }
}

/// Maximum cumulative bytes read from a remote caller before authentication succeeds.
pub const MAX_PRE_AUTH_BYTES: usize = 16 * 1024;

/// Full-duplex TLS carrier where blocking socket reads never hold the TLS state lock.
struct TlsCarrier {
    reader_tcp: TcpStream,
    writer_tcp: Mutex<TcpStream>,
    tls: Mutex<Connection>,
}

impl TlsCarrier {
    fn establish(
        mut stream: TcpStream,
        mut connection: Connection,
        deadline: Instant,
    ) -> io::Result<Self> {
        let _ = stream.set_nodelay(true);
        while connection.is_handshaking() {
            apply_tcp_deadline(&stream, deadline)?;
            connection.complete_io(&mut stream)?;
        }
        let writer_tcp = stream.try_clone()?;
        Ok(Self {
            reader_tcp: stream,
            writer_tcp: Mutex::new(writer_tcp),
            tls: Mutex::new(connection),
        })
    }

    fn flush_tls_writes(&self, tls: &mut Connection) -> io::Result<()> {
        if !tls.wants_write() {
            return Ok(());
        }
        let mut out = Vec::new();
        while tls.wants_write() {
            tls.write_tls(&mut out)?;
        }
        lock(&self.writer_tcp).write_all(&out)
    }
}

impl Carrier for TlsCarrier {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        loop {
            {
                let mut tls = lock(&self.tls);
                match tls.reader().read(into) {
                    Ok(n) => return Ok(n),
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                    Err(err) => return Err(err),
                }
            }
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
            lock(&self.writer_tcp).write_all(&out)?;
        }
        Ok(written)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        self.reader_tcp.set_read_timeout(Some(reading))?;
        lock(&self.writer_tcp).set_write_timeout(writing)
    }

    fn hang_up(&self) {
        let _ = self.reader_tcp.shutdown(Shutdown::Both);
    }

    fn is_here(&self) -> bool {
        false
    }
}

/// Wraps a byte [`Carrier`] with pre-authentication defences: a cumulative [`MAX_PRE_AUTH_BYTES`]
/// read cap, a hard authentication deadline overriding [`Carrier::wait_at_most`], and explicit
/// [`admit`](Self::admit) promotion once Ed25519 authentication succeeds.
pub struct PreAuthCarrier<C> {
    inner: C,
    admitted: AtomicBool,
    pre_auth_read: AtomicUsize,
    deadline: Mutex<Option<Instant>>,
    requested_wait: Mutex<Option<(Duration, Option<Duration>)>>,
}

impl<C: Carrier> PreAuthCarrier<C> {
    pub fn new(inner: C, timeout: Duration) -> Self {
        Self::with_deadline(inner, Instant::now() + timeout)
    }

    pub fn with_deadline(inner: C, deadline: Instant) -> Self {
        Self {
            inner,
            admitted: AtomicBool::new(false),
            pre_auth_read: AtomicUsize::new(0),
            deadline: Mutex::new(Some(deadline)),
            requested_wait: Mutex::new(None),
        }
    }

    /// Promotes the connection to authenticated and lifts both pre-authentication limits.
    pub fn admit(&self) {
        self.admitted.store(true, Relaxed);
        *lock(&self.deadline) = None;
        if let Some((reading, writing)) = *lock(&self.requested_wait) {
            let _ = self.inner.wait_at_most(reading, writing);
        }
    }

    fn apply_deadline(&self) -> io::Result<()> {
        let Some(deadline) = *lock(&self.deadline) else {
            return Ok(());
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.inner.wait_at_most(left, Some(left))
    }
}

impl<C: Carrier> Carrier for PreAuthCarrier<C> {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        self.apply_deadline()?;
        let n = self.inner.read(into)?;
        if !self.admitted.load(Relaxed) {
            if lock(&self.deadline).is_some_and(|deadline| Instant::now() >= deadline) {
                self.hang_up();
                return Err(io::ErrorKind::TimedOut.into());
            }
            if self.pre_auth_read.fetch_add(n, Relaxed).saturating_add(n) > MAX_PRE_AUTH_BYTES {
                self.hang_up();
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        Ok(n)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        self.apply_deadline()?;
        self.inner.write(bytes)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        *lock(&self.requested_wait) = Some((reading, writing));
        if lock(&self.deadline).is_some() {
            return Ok(());
        }
        self.inner.wait_at_most(reading, writing)
    }

    fn hang_up(&self) {
        self.inner.hang_up();
    }

    fn is_here(&self) -> bool {
        self.inner.is_here()
    }

    fn is_paired_and_encrypted(&self) -> bool {
        self.admitted.load(Relaxed)
    }
}

fn apply_tcp_deadline(stream: &TcpStream, deadline: Instant) -> io::Result<()> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(left))?;
    stream.set_write_timeout(Some(left))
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
        #[serde(default)]
        protocol: Option<u32>,
    },
    Device {
        device_id: DeviceId,
        signature: Vec<u8>,
        build: Build,
        #[serde(default)]
        protocol: Option<u32>,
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
        #[serde(default)]
        protocol: Option<u32>,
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

fn say_frame(voice: &Voice, value: &impl Serialize) -> io::Result<()> {
    voice.try_send(&Frame::new(0, value)?)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    digest(&SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 is 32 bytes")
}

#[cfg(any(test, feature = "service"))]
pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
