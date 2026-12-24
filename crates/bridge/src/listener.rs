use std::{
    fs::{self, DirBuilder, Permissions},
    io,
    os::unix::{
        fs::{DirBuilderExt as _, PermissionsExt as _},
        net::{UnixListener, UnixStream},
    },
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// A socket that only the user's own programs can reach. Dropping it takes the socket away; those
/// who are connected stay so.
pub struct Listener {
    address: String,
    closed: Arc<AtomicBool>,
}

impl Listener {
    /// Listens at `name` in `folder`, which is created if needed and closed to other users.
    /// Fails with [`io::ErrorKind::AddrInUse`] if somebody listens there.
    ///
    /// `serve` is called on a thread of its own for each program that connects.
    pub fn open(
        folder: &Path,
        name: &str,
        serve: impl Fn(UnixStream) + Send + Sync + 'static,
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

impl Drop for Listener {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        // Wakes the listening thread, which then sees that it is over.
        let _ = UnixStream::connect(&self.address);
        let _ = fs::remove_file(&self.address);
    }
}

fn accept<F>(listener: &UnixListener, closed: &AtomicBool, serve: &Arc<F>)
where
    F: Fn(UnixStream) + Send + Sync + 'static,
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
