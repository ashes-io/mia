//! The service's end of a page: what puts its pictures where the window finds them.

#[cfg(unix)]
use std::os::unix::fs::FileExt as _;
use std::{fs::File, io, sync::Arc};

use async_channel::Receiver;
use mia_browser::{Event, Events, PageId, Picture, Screen, View};
#[cfg(unix)]
use uuid::Uuid;

#[cfg(unix)]
use super::START;
use super::{Main, PIECES, Place, Said, SharedMemory, Shown};
use crate::{
    errands::Errands,
    frames::{Frame, Frames, Voice},
};

impl SharedMemory {
    /// `None` if it is not to be found here.
    #[cfg(unix)]
    fn open(&self) -> Option<[File; PIECES]> {
        let open = |name: &String| {
            let piece = File::options().read(true).write(true).open(name).ok()?;
            let mut sign = [0; size_of::<Uuid>()];
            piece.read_exact_at(&mut sign, 0).ok()?;
            (sign == *self.sign.as_bytes()).then_some(piece)
        };
        let [one, other] = &self.pieces;
        Some([open(one)?, open(other)?])
    }

    #[cfg(windows)]
    fn open(&self) -> Option<[File; PIECES]> {
        None
    }
}

/// Shows a page to a window until that has enough. This is the service's end.
pub fn show(
    page: PageId,
    view: View,
    events: Events,
    memory: Option<SharedMemory>,
    voice: Arc<Voice>,
    mut frames: Frames,
) -> io::Result<()> {
    frames.settle()?;
    let errands = Arc::new(Errands::new(voice.clone())?);
    frames.answer_through({
        let errands = errands.clone();
        move |answer| errands.pass_on(answer)
    });
    let view = Arc::new(view);
    let memory = memory.filter(|_| voice.may_share());
    let easel = Easel {
        memory: memory.and_then(|it| it.open()),
        turn: 0,
        last: None,
    };
    let in_flight = if easel.memory.is_some() { PIECES } else { 1 };
    let (free, freed) = async_channel::bounded(in_flight);
    for _ in 0..in_flight {
        let _ = free.try_send(());
    }
    let task = tell(page, view.clone(), events, easel, voice, freed);
    errands.begin(0, Box::pin(task));

    while let Ok((_, said)) = frames.next()
        && let Ok(said) = serde_json::from_slice(&said)
    {
        match said {
            Said::Resize(size) => view.resize(size),
            Said::Input(input) => view.input(input),
            Said::Offer(text) => view.offer(text),
            Said::Go(to) => view.go(to),
            Said::TakeControl => view.take_control(),
            Said::Answer { accept, text } => view.answer(accept, text),
            Said::GiveFiles(files) => view.give_files(&files),
            Said::UploadFiles(files) => {
                let mut paths = Vec::with_capacity(files.len());
                for (name, bytes) in files {
                    if let Ok(path) = view.keep_upload(&name, &bytes) {
                        paths.push(path);
                    }
                }
                view.give_files(&paths);
            }
            Said::Copied => drop(free.try_send(())),
        }
    }
    Ok(())
}

/// Tells how the page looks whenever that has changed and the window is ready for it.
async fn tell(
    page: PageId,
    view: Arc<View>,
    events: Events,
    mut easel: Easel,
    voice: Arc<Voice>,
    free: Receiver<()>,
) {
    while free.recv().await.is_ok() {
        // Leave out frames that were drawn while the last one was still on its way.
        while let Some(event) = events.try_next() {
            if matches!(event, Event::Died) {
                return voice.hang_up();
            }
        }
        match easel.show(&view.screen()) {
            Ok(frame) => voice.send(&frame),
            Err(_) => break,
        }
        loop {
            match events.next().await {
                Some(Event::Drawn(it)) if it == page => break,
                Some(Event::Died) | None => return voice.hang_up(),
                Some(_) => {}
            }
        }
    }
    voice.hang_up();
}

/// Where the service puts its pictures for the window.
struct Easel {
    /// The memory of the window, if it can be used.
    memory: Option<[File; PIECES]>,
    /// How many screens there have been.
    turn: usize,
    /// The last picture of the page.
    last: Option<Arc<Picture>>,
}

impl Easel {
    fn show(&mut self, screen: &Screen) -> io::Result<Frame> {
        let piece = self.memory.as_ref().map(|it| &it[self.turn % PIECES]);
        let mut following = Vec::new();
        let mut end = 0;
        let mut put = |picture: &Picture| {
            let (at, width, height) = (end, picture.width, picture.height);
            let (length, compressed) = match piece {
                #[cfg(unix)]
                Some(piece) => {
                    piece.write_all_at(&picture.pixels, START + at)?;
                    (picture.pixels.len() as u64, false)
                }
                #[cfg(windows)]
                Some(_piece) => return Err(io::ErrorKind::Unsupported.into()),
                None => match qoi::encode_to_vec(&picture.pixels, width, height) {
                    Ok(encoded) => {
                        let len = encoded.len() as u64;
                        following.extend(encoded);
                        (len, true)
                    }
                    Err(_) => {
                        following.extend(&picture.pixels);
                        (picture.pixels.len() as u64, false)
                    }
                },
            };
            end += length;
            io::Result::Ok(Place {
                at,
                length,
                width,
                height,
                compressed,
            })
        };
        let picture = match &screen.picture {
            None => Main::None,
            Some(it) if self.last.as_ref().is_some_and(|last| Arc::ptr_eq(last, it)) => Main::Same,
            Some(it) => Main::New(put(it)?),
        };
        let popups = screen.popups.iter();
        let popups = popups.map(|popup| Ok((popup.at, put(&popup.picture)?)));
        let shown = Shown {
            is_shared: piece.is_some(),
            picture,
            popups: popups.collect::<io::Result<_>>()?,
            cursor: screen.cursor.into(),
            caret: screen.caret,
        };
        self.last.clone_from(&screen.picture);
        self.turn += 1;
        let shown = serde_json::to_vec(&shown)?;
        let length = (shown.len() as u64).to_le_bytes();
        Ok(Frame::of(0, &[&length, &shown, &following]))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn memory_is_shared_only_if_it_is_the_one_that_is_meant() {
        let (shared, made) = SharedMemory::make().unwrap();
        let [_, other] = shared.open().unwrap();
        other.write_all_at(b"blue", START).unwrap();
        let mut seen = [0; 4];
        made[1].read_exact_at(&mut seen, START).unwrap();
        assert_eq!(&seen, b"blue");

        let foreign = SharedMemory {
            sign: Uuid::new_v4(),
            ..shared
        };
        assert!(foreign.open().is_none());
        let gone = SharedMemory::make().map(|(shared, _)| shared).unwrap();
        assert!(gone.open().is_none());
    }
}
