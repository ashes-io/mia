//! WebSocket, which the server speaks on its socket: messages of text in both directions.

#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::{
    io::{self, BufRead as _, BufReader, Read, Write},
    net::TcpStream,
    sync::mpsc::{self, Sender},
    thread,
};

use serde::Serialize;

/// The key proves to a client that no cache has answered, and here there is none.
const GREETING: &str = "GET / HTTP/1.1\r\nHost: codex\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
                        Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: bWlhIHNheXMgaGVsbG8uLg==\r\n\r\n";

const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// Marks the last frame of a message.
const LAST: u8 = 0x80;
/// Marks a frame that is masked, as all from a client have to be.
const MASKED: u8 = 0x80;

pub trait Stream: Read + Write + Send + 'static {
    fn clone_stream(&self) -> io::Result<Self>
    where
        Self: Sized;
}

#[cfg(unix)]
impl Stream for UnixStream {
    fn clone_stream(&self) -> io::Result<Self> {
        self.try_clone()
    }
}

impl Stream for TcpStream {
    fn clone_stream(&self) -> io::Result<Self> {
        self.try_clone()
    }
}

/// The way to the server.
pub struct Socket {
    /// Goes through a thread, so that nobody waits for a server that does not read.
    frames: Sender<Vec<u8>>,
}

/// What the server says, up to its end.
pub struct Messages<S> {
    stream: BufReader<S>,
    frames: Sender<Vec<u8>>,
}

/// Greets the server that listens at the other end.
pub fn greet<S: Stream>(mut stream: S) -> io::Result<(Socket, Messages<S>)> {
    stream.write_all(GREETING.as_bytes())?;
    let mut answer = BufReader::new(stream.clone_stream()?);
    let mut line = String::new();
    answer.read_line(&mut line)?;
    if line.split(' ').nth(1) != Some("101") {
        return Err(io::Error::other(line));
    }
    while line != "\r\n" {
        line.clear();
        if answer.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
    let (frames, written) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        // A server that is gone does not hear it.
        written
            .iter()
            .try_for_each(|frame| stream.write_all(&frame))
    });
    let messages = Messages {
        stream: answer,
        frames: frames.clone(),
    };
    Ok((Socket { frames }, messages))
}

impl Socket {
    /// Sends one message of JSON.
    pub fn send(&self, message: &impl Serialize) {
        let text = serde_json::to_vec(message).expect("only plain data is sent");
        let _ = self.frames.send(frame(TEXT, &text));
    }
}

/// A whole message in one frame. The mask is there to protect caches from browsers, so here it is
/// all zeros, which leave the content as it is.
fn frame(kind: u8, content: &[u8]) -> Vec<u8> {
    let mut frame = vec![LAST | kind];
    let length = content.len();
    if let Ok(length @ ..126) = u8::try_from(length) {
        frame.push(MASKED | length);
    } else if let Ok(length) = u16::try_from(length) {
        frame.push(MASKED | 126);
        frame.extend(length.to_be_bytes());
    } else {
        frame.push(MASKED | 127);
        frame.extend((length as u64).to_be_bytes());
    }
    frame.extend([0; 4]);
    frame.extend(content);
    frame
}

impl<S: Read> Messages<S> {
    fn read(&mut self) -> io::Result<Option<String>> {
        let mut message = Vec::new();
        loop {
            let [first, length] = self.bytes()?;
            let length = match length {
                126 => u16::from_be_bytes(self.bytes()?).into(),
                127 => u64::from_be_bytes(self.bytes()?),
                length => length.into(),
            };
            let mut content = Vec::new();
            let read = (&mut self.stream).take(length).read_to_end(&mut content)?;
            if read as u64 != length {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            match first & 0xf {
                CONTINUATION | TEXT => {
                    message.append(&mut content);
                    if first & LAST != 0 {
                        return Ok(Some(String::from_utf8_lossy(&message).into_owned()));
                    }
                }
                PING => {
                    let _ = self.frames.send(frame(PONG, &content));
                }
                CLOSE => return Ok(None),
                _ => {}
            }
        }
    }

    fn bytes<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.stream.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

impl<S: Read> Iterator for Messages<S> {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        self.read().ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn tcp_stream_speaks_the_same_websocket_protocol() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut greeting = [0; GREETING.len()];
            stream.read_exact(&mut greeting).unwrap();
            stream
                .write_all(b"HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\n\r\n")
                .unwrap();
            stream.write_all(b"\x81\x05Hello\x88\x00").unwrap();
        });
        let client = TcpStream::connect(addr).unwrap();
        let (_socket, messages) = greet(client).unwrap();
        assert_eq!(messages.collect::<Vec<_>>(), ["Hello".to_owned()]);
        server.join().unwrap();
    }

    #[cfg(unix)]
    mod unix_tests {
        use super::*;

        /// What a server says, as it is on the wire, and what it hears.
        fn talk(said: &[u8]) -> (Socket, Messages<UnixStream>, UnixStream) {
            let (client, mut server) = UnixStream::pair().unwrap();
            server
                .write_all(b"HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\n\r\n")
                .unwrap();
            server.write_all(said).unwrap();
            let (socket, messages) = greet(client).unwrap();
            let mut greeting = [0; GREETING.len()];
            server.read_exact(&mut greeting).unwrap();
            (socket, messages, server)
        }

        #[test]
        fn messages_come_in_one_piece_or_in_several() {
            let mut said = b"\x81\x05Hello".to_vec();
            said.extend(b"\x01\x03Hel\x89\x02hi\x80\x02lo");
            said.extend(b"\x81\x7e\x01\x00");
            said.extend([b'x'; 256]);
            said.extend(b"\x88\x00\x81\x04more");
            let (_socket, messages, mut server) = talk(&said);
            let expected = ["Hello".to_owned(), "Hello".into(), "x".repeat(256)];
            assert_eq!(messages.collect::<Vec<_>>(), expected);
            // It has asked whether anyone is there.
            let mut answer = [0; 8];
            server.read_exact(&mut answer).unwrap();
            assert_eq!(answer, *b"\x8a\x82\0\0\0\0hi");
        }

        #[test]
        fn the_length_of_a_message_has_the_form_that_it_needs() {
            let (socket, _messages, mut server) = talk(b"");
            for (length, header) in [
                (125, b"\x81\xfd".to_vec()),
                (126, b"\x81\xfe\x00\x7e".to_vec()),
                (65_535, b"\x81\xfe\xff\xff".to_vec()),
                (65_536, b"\x81\xff\0\0\0\0\0\x01\0\0".to_vec()),
            ] {
                // Its quotation marks count as well.
                socket.send(&"x".repeat(length - 2));
                let mut frame = vec![0; header.len() + 4 + length];
                server.read_exact(&mut frame).unwrap();
                assert_eq!(frame[..header.len()], header, "{length}");
                assert_eq!(frame[header.len()..][..5], *b"\0\0\0\0\"");
            }
        }

        #[test]
        fn a_server_that_speaks_something_else_is_refused() {
            let (client, mut server) = UnixStream::pair().unwrap();
            server.write_all(b"HTTP/1.1 404 Not Found\r\n\r\n").unwrap();
            assert!(greet(client).is_err());
        }
    }
}
