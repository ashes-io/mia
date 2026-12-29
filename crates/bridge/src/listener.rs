use std::{
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
#[cfg(unix)]
use std::{
    fs::{DirBuilder, Permissions},
    os::unix::{
        fs::{DirBuilderExt as _, PermissionsExt as _},
        net::{UnixListener, UnixStream},
    },
};
#[cfg(windows)]
use std::{
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
};

use crate::wire::Stream;

/// A socket that only the user's own programs can reach. Dropping it takes the socket away; those
/// who are connected stay so.
#[cfg(unix)]
pub struct Listener {
    address: String,
    closed: Arc<AtomicBool>,
}

/// A loopback listener recorded in a file of the user's folder. Dropping it takes the file away;
/// those who are connected stay so.
#[cfg(windows)]
pub struct Listener {
    file: PathBuf,
    path: String,
    address: SocketAddr,
    closed: Arc<AtomicBool>,
}

#[cfg(unix)]
impl Listener {
    /// Listens at `name` in `folder`, which is created if needed and closed to other users.
    /// Fails with [`io::ErrorKind::AddrInUse`] if somebody listens there.
    ///
    /// `serve` is called on a thread of its own for each program that connects.
    pub fn open(
        folder: &Path,
        name: &str,
        serve: impl Fn(Stream) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let folder = std::path::absolute(folder)?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)?;
        fs::set_permissions(&folder, Permissions::from_mode(0o700))?;
        let address = folder
            .join(name)
            .into_os_string()
            .into_string()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidFilename))?;

        if UnixStream::connect(&address).is_ok() {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        if let Err(error) = fs::remove_file(&address)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        let listener = UnixListener::bind(&address)?;
        fs::set_permissions(&address, Permissions::from_mode(0o600))?;

        let closed = Arc::new(AtomicBool::new(false));
        thread::Builder::new().name(name.into()).spawn({
            let closed = closed.clone();
            move || accept(&listener, &closed, &Arc::new(serve))
        })?;
        Ok(Self { address, closed })
    }

    /// Where programs connect.
    pub fn address(&self) -> &str {
        &self.address
    }
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        // Wakes the listening thread, which then sees that it is over.
        let _ = UnixStream::connect(&self.address);
        let _ = fs::remove_file(&self.address);
    }
}

#[cfg(unix)]
fn accept<F>(listener: &UnixListener, closed: &AtomicBool, serve: &Arc<F>)
where
    F: Fn(Stream) + Send + Sync + 'static,
{
    for stream in listener.incoming() {
        if closed.load(Ordering::Acquire) {
            return;
        }
        let serve = serve.clone();
        let served = stream.and_then(|stream| {
            thread::Builder::new()
                .name("caller".into())
                .spawn(move || serve(stream))
        });
        if served.is_err() {
            // Out of files or threads. Trying again at once would only spin.
            thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(windows)]
impl Listener {
    /// Listens on loopback and records its address at `name` in `folder`.
    /// Fails with [`io::ErrorKind::AddrInUse`] if somebody already listens at the recorded port.
    pub fn open(
        folder: &Path,
        name: &str,
        serve: impl Fn(Stream) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::open_recorded(folder, name, None, serve)
    }

    /// Like [`open`](Self::open), and records `secret` beside the address in `name`.
    pub fn open_with_secret(
        folder: &Path,
        name: &str,
        secret: &str,
        serve: impl Fn(Stream) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::open_recorded(folder, name, Some(secret), serve)
    }

    fn open_recorded(
        folder: &Path,
        name: &str,
        secret: Option<&str>,
        serve: impl Fn(Stream) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let folder = std::path::absolute(folder)?;
        fs::create_dir_all(&folder)?;
        let file = folder.join(name);
        let path = file
            .clone()
            .into_os_string()
            .into_string()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidFilename))?;
        if is_open(&file) {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let address = listener.local_addr()?;
        let record = match secret {
            Some(secret) => format!("{address} {secret}"),
            None => address.to_string(),
        };
        fs::write(&file, record)?;

        let closed = Arc::new(AtomicBool::new(false));
        thread::Builder::new().name(name.into()).spawn({
            let closed = closed.clone();
            move || accept(&listener, &closed, &Arc::new(serve))
        })?;
        Ok(Self {
            file,
            path,
            address,
            closed,
        })
    }

    /// Where programs connect.
    pub fn address(&self) -> &str {
        &self.path
    }
}

#[cfg(windows)]
impl Drop for Listener {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let prefix = self.address.to_string();
        if fs::read_to_string(&self.file)
            .ok()
            .is_some_and(|text| text.starts_with(&prefix))
        {
            let _ = fs::remove_file(&self.file);
        }
        // Wakes the listening thread, which then sees that it is over.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(50));
    }
}

#[cfg(windows)]
pub(crate) fn is_open(file: &Path) -> bool {
    let Ok(recorded) = fs::read_to_string(file) else {
        return false;
    };
    let Some(Ok(address)) = recorded
        .split_whitespace()
        .next()
        .map(str::parse::<SocketAddr>)
    else {
        return false;
    };
    TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok()
}

#[cfg(windows)]
fn accept<F>(listener: &TcpListener, closed: &AtomicBool, serve: &Arc<F>)
where
    F: Fn(Stream) + Send + Sync + 'static,
{
    for stream in listener.incoming() {
        if closed.load(Ordering::Acquire) {
            return;
        }
        let serve = serve.clone();
        let served = stream.and_then(|stream| {
            let _ = stream.set_nodelay(true);
            thread::Builder::new()
                .name("caller".into())
                .spawn(move || serve(stream))
        });
        if served.is_err() {
            // Out of files or threads. Trying again at once would only spin.
            thread::sleep(Duration::from_millis(100));
        }
    }
}
