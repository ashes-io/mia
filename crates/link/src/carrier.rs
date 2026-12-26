//! What carries the bytes from one end to the other. Whatever is peculiar to one way of reaching
//! the other end is here, and nothing else in the link knows which way it is.

use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    os::unix::net::UnixStream,
    sync::Arc,
    time::Duration,
};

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
pub fn of_this_user(stream: UnixStream) -> io::Result<Arc<dyn Carrier>> {
    match is_from(&stream, geteuid())? {
        true => Ok(Arc::new(stream)),
        false => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

fn is_from(stream: &UnixStream, user: Uid) -> io::Result<bool> {
    Ok(socket_peercred(stream)?.uid == user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_foreign_user_is_told_from_the_own_one() {
        let (stream, _other) = UnixStream::pair().unwrap();
        assert!(is_from(&stream, geteuid()).unwrap());
        let foreign = Uid::from_raw(geteuid().as_raw() + 1);
        assert!(!is_from(&stream, foreign).unwrap());
    }
}
