//! What both ends send: frames, each in one binary message of a WebSocket.
//!
//! One thread of an end reads, and others write. So there are two of tungstenite's WebSockets on
//! each connection: one only reads, the other one only writes.

use std::{
    io::{self, Read, Write},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use serde::Serialize;
use tungstenite::{
    Bytes, Error, HandshakeError, Message, WebSocket, accept_hdr_with_config,
    client::client_with_config,
    error::ProtocolError,
    handshake::{
        HandshakeRole,
        server::{ErrorResponse, Request, Response},
    },
    http::StatusCode,
    protocol::{Role, WebSocketConfig},
};

use crate::carrier::Carrier;

/// Counts the questions of a window. Under 0 the service speaks by itself.
pub type Number = u64;

/// The number comes first.
const HEAD: usize = size_of::<Number>();

/// Something to send, whole or not at all.
pub struct Frame(Bytes);

impl Frame {
    /// Fails if there is a name of a file in it that is not valid text.
    pub fn new(number: Number, said: &impl Serialize) -> serde_json::Result<Self> {
        let mut bytes = number.to_le_bytes().to_vec();
        serde_json::to_writer(&mut bytes, said)?;
        Ok(Self(bytes.into()))
    }

    /// A frame with these bytes, one part after the other.
    pub fn of(number: Number, parts: &[&[u8]]) -> Self {
        let mut bytes = number.to_le_bytes().to_vec();
        parts.iter().for_each(|part| bytes.extend(*part));
        Self(bytes.into())
    }
}

#[cfg(feature = "service")]
impl Frame {
    /// Nothing more will be said under this number.
    pub fn last(number: Number) -> Self {
        Self::of(number, &[])
    }
}

/// How large a message may be before the two ends have met, and after that. Nothing that mia says
/// is larger: a picture of a page on the largest screens has half as much.
const SMALL: usize = 4 << 10;
const LARGE: usize = 256 << 20;

/// How long the two may wait for each other.
#[derive(Clone, Copy)]
struct Patience {
    /// The window asks this often whether the service is there. That is also how the service
    /// knows that the window is.
    pulse: Duration,
    /// Whoever has said nothing at all for so long is gone.
    silence: Duration,
}

/// While they meet, each has something to say at once.
pub const MEETING: Duration = Duration::from_secs(10);

const TALKING: Patience = Patience {
    pulse: Duration::from_secs(15),
    silence: Duration::from_secs(45),
};

/// Makes a WebSocket of a connection. Whoever has called is the client.
pub fn open(carrier: Arc<dyn Carrier>, role: Role) -> io::Result<(Arc<Voice>, Frames)> {
    carrier.wait_at_most(MEETING, Some(MEETING))?;
    let config = WebSocketConfig::default()
        // Each message goes out at once.
        .write_buffer_size(0)
        .max_message_size(Some(SMALL))
        .max_frame_size(Some(SMALL));
    let mouth = Mouth(carrier.clone());
    let voice = Arc::new(Voice {
        carrier: carrier.clone(),
        mouth: Mutex::new(WebSocket::from_raw_socket(mouth, role, Some(config))),
    });
    let ear = Ear {
        carrier: carrier.clone(),
        heard: Instant::now(),
        answer: Box::new({
            let voice = voice.clone();
            move |bytes| voice.pass_on(bytes)
        }),
    };
    let ear = match role {
        // There is nobody else who could be meant, but a WebSocket wants a name.
        Role::Client => client_with_config("ws://mia", ear, Some(config))
            .map(|(ear, _)| ear)
            .map_err(not_met)?,
        Role::Server => accept_hdr_with_config(
            ear,
            |request: &Request, mut response: Response| {
                // No page in a browser may open a connection to mia.
                if request.headers().contains_key("Origin") {
                    let mut forbidden = ErrorResponse::new(None);
                    *forbidden.status_mut() = StatusCode::FORBIDDEN;
                    return Err(forbidden);
                }
                response.headers_mut().remove("Server");
                Ok(response)
            },
            Some(config),
        )
        .map_err(not_met)?,
    };
    let frames = Frames {
        ear: Box::new(ear),
        voice: voice.clone(),
        patience: Patience {
            pulse: MEETING,
            silence: MEETING,
        },
        asked: None,
        role,
    };
    Ok((voice, frames))
}

/// The frames that come in.
pub struct Frames {
    ear: Box<WebSocket<Ear>>,
    voice: Arc<Voice>,
    patience: Patience,
    /// When this end has asked last whether the other one is there, if it does so.
    asked: Option<Instant>,
    role: Role,
}

impl Frames {
    /// The two have met. From now on large messages may come, and none for as long as it takes.
    pub fn settle(&mut self) -> io::Result<()> {
        self.ear.set_config(|config| {
            config.max_message_size = Some(LARGE);
            config.max_frame_size = Some(LARGE);
        });
        self.be_patient(TALKING)
    }

    fn be_patient(&mut self, patience: Patience) -> io::Result<()> {
        self.patience = patience;
        self.asked = (self.role == Role::Client).then(Instant::now);
        self.voice.carrier.wait_at_most(patience.pulse, None)
    }

    /// The next frame. Fails once the other end is gone, even if that was in the middle of one,
    /// and after that nothing can be said to it either.
    pub fn next(&mut self) -> io::Result<(Number, Bytes)> {
        let next = self.hear();
        if next.is_err() {
            self.voice.hang_up();
        }
        next
    }

    fn hear(&mut self) -> io::Result<(Number, Bytes)> {
        loop {
            if self
                .asked
                .is_some_and(|it| it.elapsed() >= self.patience.pulse)
            {
                self.asked = Some(Instant::now());
                self.voice.speak(Message::Ping(Bytes::new()))?;
            }
            match self.ear.read() {
                Ok(Message::Binary(mut said)) => {
                    let (number, _) = said.split_first_chunk().ok_or(io::ErrorKind::InvalidData)?;
                    let number = Number::from_le_bytes(*number);
                    return Ok((number, said.split_off(HEAD)));
                }
                Ok(Message::Ping(_) | Message::Pong(_)) => {}
                Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
                Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {
                    if self.ear.get_ref().heard.elapsed() >= self.patience.silence {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                }
                Err(error) => return Err(broken(error)),
            }
        }
    }
}

#[cfg(feature = "service")]
impl Frames {
    /// Whoever listens here must not wait for the other end to read. `answer` gets what this end
    /// has to say meanwhile to keep the connection, and passes it on to [`Voice::pass_on`].
    pub fn answer_through(&mut self, answer: impl Fn(&[u8]) + Send + 'static) {
        self.ear.get_mut().answer = Box::new(answer);
    }
}

/// Speaks to the other end.
pub struct Voice {
    carrier: Arc<dyn Carrier>,
    mouth: Mutex<WebSocket<Mouth>>,
}

impl Voice {
    /// Fails if the other end is gone. Part of it may have gone out then, so this hangs up.
    pub fn try_send(&self, frame: &Frame) -> io::Result<()> {
        self.speak(Message::Binary(frame.0.clone()))
    }

    /// Passes on what [`Frames`] has to answer.
    pub fn pass_on(&self, answer: &[u8]) {
        if lock(&self.mouth).get_mut().write_all(answer).is_err() {
            self.hang_up();
        }
    }

    pub fn hang_up(&self) {
        self.carrier.hang_up();
    }

    /// Both ends are on one machine, so what one has in its memory the other one can see.
    pub fn may_share(&self) -> bool {
        self.carrier.is_here()
    }

    /// Whether secrets may go over this connection: on the same machine, or from another computer
    /// that is paired and speaks over an encrypted line.
    pub fn may_carry_secrets(&self) -> bool {
        self.carrier.is_here() || self.carrier.is_paired_and_encrypted()
    }

    fn speak(&self, message: Message) -> io::Result<()> {
        let said = lock(&self.mouth).send(message).map_err(broken);
        if said.is_err() {
            self.hang_up();
        }
        said
    }
}

#[cfg(feature = "browser")]
impl Voice {
    /// Once the other end has gone, nothing said is heard, and nobody minds.
    pub fn send(&self, frame: &Frame) {
        let _ = self.try_send(frame);
    }
}

#[cfg(feature = "service")]
impl Voice {
    /// Like [`send`](Self::send), with something that can always be written.
    pub fn say(&self, number: Number, said: &impl Serialize) {
        self.send(&Frame::new(number, said).expect("what mia can save, it can say"));
    }
}

/// The WebSocket that reads has this. What it writes are answers, such as to a ping.
struct Ear {
    carrier: Arc<dyn Carrier>,
    /// When something has come last.
    heard: Instant,
    answer: Answer,
}

type Answer = Box<dyn Fn(&[u8]) + Send>;

impl Read for Ear {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = again(|| self.carrier.read(into));
        if read.is_ok() {
            self.heard = Instant::now();
        }
        read
    }
}

impl Write for Ear {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (self.answer)(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The WebSocket that writes has this. It never reads.
struct Mouth(Arc<dyn Carrier>);

impl Read for Mouth {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl Write for Mouth {
    /// Writes all of it. tungstenite would move what is left of a large message each time.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut left = bytes;
        while !left.is_empty() {
            match again(|| self.0.write(left))? {
                0 => return Err(io::ErrorKind::WriteZero.into()),
                written => left = &left[written..],
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Does it until no signal has come in between.
fn again<T>(mut it: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match it() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            done => return done,
        }
    }
}

fn not_met<Side: HandshakeRole>(error: HandshakeError<Side>) -> io::Error {
    match error {
        HandshakeError::Interrupted(_) => io::ErrorKind::TimedOut.into(),
        HandshakeError::Failure(error) => broken(error),
    }
}

fn broken(error: Error) -> io::Error {
    use ProtocolError::{HandshakeIncomplete, ResetWithoutClosingHandshake};
    match error {
        Error::Io(error) => error,
        Error::ConnectionClosed
        | Error::AlreadyClosed
        | Error::Protocol(HandshakeIncomplete | ResetWithoutClosingHandshake) => {
            io::ErrorKind::UnexpectedEof.into()
        }
        error => io::Error::new(io::ErrorKind::InvalidData, error),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(all(test, unix, feature = "service"))]
mod tests {
    use std::{os::unix::net::UnixStream, sync::mpsc, thread};

    use super::*;

    const SHORT: Patience = Patience {
        pulse: Duration::from_millis(20),
        silence: Duration::from_millis(300),
    };

    /// A window and a service that have just found each other.
    fn both() -> [(Arc<Voice>, Frames); 2] {
        let (window, service) = UnixStream::pair().unwrap();
        let service = thread::spawn(move || open(Arc::new(service), Role::Server).unwrap());
        let window = open(Arc::new(window), Role::Client).unwrap();
        [window, service.join().unwrap()]
    }

    #[test]
    fn whoever_says_nothing_at_all_is_gone() {
        let [(_window, mut from_service), (service, mut from_window)] = both();
        from_service.be_patient(SHORT).unwrap();
        from_window.be_patient(SHORT).unwrap();
        // The service does not listen, so it does not answer the ping either.
        let lost = from_service.next().unwrap_err();
        assert_eq!(lost.kind(), io::ErrorKind::TimedOut);
        assert!(service.try_send(&Frame::last(1)).is_err(), "it is hung up");

        let [_window, (_service, mut from_window)] = both();
        from_window.be_patient(SHORT).unwrap();
        let lost = from_window.next().unwrap_err();
        assert_eq!(lost.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn two_that_have_nothing_to_say_stay_together() {
        let [(window, mut from_service), (service, mut from_window)] = both();
        from_service.be_patient(SHORT).unwrap();
        from_window.be_patient(SHORT).unwrap();
        let hears = thread::spawn(move || from_service.next().unwrap());
        let asked = thread::spawn(move || from_window.next().unwrap());
        thread::sleep(SHORT.silence * 4);
        service.send(&Frame::of(7, &[b"seven"]));
        window.send(&Frame::of(8, &[b"eight"]));
        assert_eq!(hears.join().unwrap(), (7, Bytes::from("seven")));
        assert_eq!(asked.join().unwrap(), (8, Bytes::from("eight")));
    }

    #[test]
    fn much_can_be_said_only_once_the_two_have_met() {
        let much = Frame::of(1, &[&[7; SMALL]]);
        let [(window, _from_service), (_service, mut from_window)] = both();
        window.send(&much);
        let refused = from_window.next().unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);

        let [(window, _from_service), (_service, mut from_window)] = both();
        from_window.settle().unwrap();
        window.send(&much);
        assert_eq!(from_window.next().unwrap().1.len(), SMALL);
    }

    /// Both say far more than fits on the way, and a ping is never far.
    #[test]
    fn two_that_speak_at_the_same_time_do_not_wait_for_each_other() {
        const FRAMES: usize = 100;
        let [(window, mut from_service), (service, mut from_window)] = both();
        let often = Patience {
            pulse: Duration::from_millis(1),
            ..TALKING
        };
        for frames in [&mut from_service, &mut from_window] {
            frames.settle().unwrap();
            frames.be_patient(often).unwrap();
        }
        let (answer, answers) = mpsc::channel::<Vec<u8>>();
        from_window.answer_through(move |bytes| drop(answer.send(bytes.to_vec())));
        let hears = |mut frames: Frames| {
            thread::spawn(move || (0..FRAMES).for_each(|_| drop(frames.next().unwrap())))
        };
        let hearing = [hears(from_service), hears(from_window)];
        let speaking = [window, service.clone()].map(|voice| {
            let much = Frame::of(1, &[&vec![7; 1 << 20]]);
            thread::spawn(move || {
                (0..FRAMES).for_each(|_| voice.try_send(&much).unwrap());
                voice
            })
        });
        thread::spawn(move || answers.iter().for_each(|it| service.pass_on(&it)));
        for speaks in speaking {
            speaks.join().unwrap();
        }
        for hears in hearing {
            hears.join().unwrap();
        }
    }
}
