//! What carries the bytes from one end to the other. Whatever is peculiar to one way of reaching
//! the other end is here, and nothing else in the link knows which way it is.

use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    time::Duration,
};
#[cfg(unix)]
use std::{os::unix::net::UnixStream, sync::Arc};

#[cfg(unix)]
use rustix::{
    net::sockopt::socket_peercred,
    process::{Uid, geteuid},
};

/// A connection with the other end. One thread may read while another one writes.
pub trait Carrier: Send + Sync {
    /// What has come, or 0 bytes once the other end is gone.
    fn read(&self, into: &mut [u8]) -> io::Result<usize>;

    /// How much of it has gone out.
    fn write(&self, bytes: &[u8]) -> io::Result<usize>;

    /// How long both may take. After that they fail with [`io::ErrorKind::WouldBlock`], and can
    /// be called again.
    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()>;

    /// Ends it for both ends, and whatever reads or writes with it.
    fn hang_up(&self);

    /// Both ends are on one machine for certain, so they may share memory.
    fn is_here(&self) -> bool;

    /// Nobody else can listen in, and the other end has proved who it is.
    fn is_paired_and_encrypted(&self) -> bool {
        false
    }
}

#[cfg(unix)]
impl Carrier for UnixStream {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        Read::read(&mut &*self, into)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        Write::write(&mut &*self, bytes)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(Some(reading))?;
        self.set_write_timeout(writing)
    }

    fn hang_up(&self) {
        let _ = self.shutdown(Shutdown::Both);
    }

    fn is_here(&self) -> bool {
        true
    }
}

impl Carrier for TcpStream {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        Read::read(&mut &*self, into)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        Write::write(&mut &*self, bytes)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        self.set_read_timeout(Some(reading))?;
        self.set_write_timeout(writing)
    }

    fn hang_up(&self) {
        let _ = self.shutdown(Shutdown::Both);
    }

    fn is_here(&self) -> bool {
        false
    }
}

/// A loopback TCP connection on this machine that has proved possession of the user's cookie.
#[cfg(any(windows, test))]
pub struct LocalTcp(pub TcpStream);

#[cfg(any(windows, test))]
impl Carrier for LocalTcp {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        self.0.read(into)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        self.0.wait_at_most(reading, writing)
    }

    fn hang_up(&self) {
        self.0.hang_up();
    }

    fn is_here(&self) -> bool {
        true
    }
}

impl<C: Carrier + ?Sized> Carrier for Box<C> {
    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        (**self).read(into)
    }

    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        (**self).write(bytes)
    }

    fn wait_at_most(&self, reading: Duration, writing: Option<Duration>) -> io::Result<()> {
        (**self).wait_at_most(reading, writing)
    }

    fn hang_up(&self) {
        (**self).hang_up();
    }

    fn is_here(&self) -> bool {
        (**self).is_here()
    }

    fn is_paired_and_encrypted(&self) -> bool {
        (**self).is_paired_and_encrypted()
    }
}

/// A connection on this machine. It fails if a process of another user is at the other end.
#[cfg(unix)]
pub fn of_this_user(stream: UnixStream) -> io::Result<Arc<dyn Carrier>> {
    match is_from(&stream, geteuid())? {
        true => Ok(Arc::new(stream)),
        false => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

#[cfg(unix)]
fn is_from(stream: &UnixStream, user: Uid) -> io::Result<bool> {
    Ok(socket_peercred(stream)?.uid == user)
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn local_tcp_counts_as_here_while_plain_tcp_does_not() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let client = TcpStream::connect(addr).unwrap();
        let (server, _) = listener.accept().unwrap();
        assert!(!Carrier::is_here(&client));
        assert!(Carrier::is_here(&LocalTcp(server)));
    }

    #[cfg(unix)]
    #[test]
    fn a_foreign_user_is_told_from_the_own_one() {
        let (stream, _other) = UnixStream::pair().unwrap();
        assert!(is_from(&stream, geteuid()).unwrap());
        let foreign = Uid::from_raw(geteuid().as_raw() + 1);
        assert!(!is_from(&stream, foreign).unwrap());
    }
}
