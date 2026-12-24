//! What both ends send once they have met.

use std::{
    io::{self, BufReader, Read as _, Write as _},
    os::unix::net::UnixStream,
};

use serde::Serialize;

/// Counts the questions of a window. Under 0 the service speaks by itself.
pub type Number = u64;

/// How many bytes say how long the rest is, and which number it has.
const LENGTH: usize = 4;
const HEAD: usize = LENGTH + size_of::<Number>();

/// Something to send, whole or not at all.
pub struct Frame(Vec<u8>);

impl Frame {
    /// Fails if there is a name of a file in it that is not valid text.
    pub fn new(number: Number, said: &impl Serialize) -> serde_json::Result<Self> {
        let mut bytes = vec![0; HEAD];
        serde_json::to_writer(&mut bytes, said)?;
        Ok(Self(bytes).numbered(number))
    }

    /// A frame with these bytes, one part after the other.
    pub fn of(number: Number, parts: &[&[u8]]) -> Self {
        let mut bytes = vec![0; HEAD];
        parts.iter().for_each(|part| bytes.extend(*part));
        Self(bytes).numbered(number)
    }

    /// Nothing more will be said under this number.
    pub fn last(number: Number) -> Self {
        Self::of(number, &[])
    }

    fn numbered(mut self, number: Number) -> Self {
        let length = u32::try_from(self.0.len() - HEAD).expect("a frame has less than 4 GiB");
        self.0[..LENGTH].copy_from_slice(&length.to_le_bytes());
        self.0[LENGTH..HEAD].copy_from_slice(&number.to_le_bytes());
        self
    }

    /// Fails if the other end is gone.
    pub fn send(&self, mut to: &UnixStream) -> io::Result<()> {
        to.write_all(&self.0)
    }
}

/// The frames that come in.
pub struct Frames(BufReader<UnixStream>);

impl Frames {
    pub fn new(from: BufReader<UnixStream>) -> Self {
        Self(from)
    }

    /// The next frame. Fails once the other end is gone, even if that was in the middle of one.
    pub fn next(&mut self) -> io::Result<(Number, Vec<u8>)> {
        let mut head = [0; HEAD];
        self.0.read_exact(&mut head)?;
        let (length, number) = head.split_at(LENGTH);
        let length = u32::from_le_bytes(length.try_into().expect("four bytes"));
        let number = Number::from_le_bytes(number.try_into().expect("eight bytes"));
        // The room comes with the bytes, so nobody has it made by promising a lot.
        let mut said = Vec::new();
        let read = self.0.by_ref().take(length.into()).read_to_end(&mut said)?;
        match read == length as usize {
            true => Ok((number, said)),
            false => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}
