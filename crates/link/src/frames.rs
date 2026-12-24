//! What both ends send once they have met.

use std::{
    collections::VecDeque,
    io::{self, BufReader, IoSlice, IoSliceMut, Read, Write as _},
    mem::MaybeUninit,
    os::{
        fd::{AsFd as _, OwnedFd},
        unix::net::UnixStream,
    },
};

use rustix::{
    cmsg_space,
    net::{
        RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
        SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
    },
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

    /// Hands over a file with it. The other end needs [`WithFiles`] to get it.
    pub fn send_with(&self, file: &OwnedFd, mut to: &UnixStream) -> io::Result<()> {
        let mut space = [MaybeUninit::uninit(); cmsg_space!(ScmRights(1))];
        let mut files = SendAncillaryBuffer::new(&mut space);
        let file = [file.as_fd()];
        assert!(
            files.push(SendAncillaryMessage::ScmRights(&file)),
            "it fits"
        );
        // The file goes with the first byte, and the rest may not all go at once.
        let sent = sendmsg(
            to,
            &[IoSlice::new(&self.0)],
            &mut files,
            SendFlags::NOSIGNAL,
        )?;
        to.write_all(&self.0[sent..])
    }
}

/// The frames that come in.
pub struct Frames<Source = UnixStream>(BufReader<Source>);

/// A socket on which files are handed over.
pub struct WithFiles {
    stream: UnixStream,
    files: VecDeque<OwnedFd>,
}

impl Read for WithFiles {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let mut space = [MaybeUninit::uninit(); cmsg_space!(ScmRights(1))];
        let mut come = RecvAncillaryBuffer::new(&mut space);
        let mut into = [IoSliceMut::new(into)];
        let read = recvmsg(&self.stream, &mut into, &mut come, RecvFlags::CMSG_CLOEXEC)?;
        for message in come.drain() {
            if let RecvAncillaryMessage::ScmRights(files) = message {
                self.files.extend(files);
            }
        }
        Ok(read.bytes)
    }
}

impl Frames {
    /// From now on files may come with the frames.
    pub fn with_files(self) -> Frames<WithFiles> {
        // The other end has said nothing yet but its hello.
        let stream = self.0.into_inner();
        let files = VecDeque::new();
        Frames(BufReader::new(WithFiles { stream, files }))
    }
}

impl Frames<WithFiles> {
    /// The file that came with one of the frames up to now, each once.
    pub fn file(&mut self) -> Option<OwnedFd> {
        self.0.get_mut().files.pop_front()
    }
}

impl<Source: Read> Frames<Source> {
    pub fn new(from: BufReader<Source>) -> Self {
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
