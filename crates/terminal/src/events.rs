use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use crate::{pump::Exit, status::Status, terminal::lock};

/// Something a program did that others may want to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The screen has changed. Not sent again until this one has been received.
    Screen,
    /// The title has changed. Not sent again until this one has been received.
    Title,
    /// The bell rang. Not sent again until this one has been received.
    Bell,
    /// The program declared its state, or `None`: what it last declared no longer holds.
    Status(Option<Status>),
    /// The program has something to tell the user. The texts are display text and untrusted.
    Notification { title: Option<String>, body: String },
    /// The program asks to put this text on the clipboard.
    Copy(String),
    /// The program has ended. Nothing it left running may survive it; `Terminal::wait` waits
    /// for that too.
    Exited(Exit),
}

/// How many events may wait for one follower. Beyond that the oldest are lost, so that a program
/// cannot fill the memory and the last state of things still arrives.
const CAPACITY: usize = 256;

/// The events of one terminal from the moment of subscribing, in order.
pub struct Events {
    receiver: async_channel::Receiver<Event>,
    waiting: Arc<Waiting>,
}

impl Events {
    /// The next event, or `None` once no more will come.
    pub async fn next(&self) -> Option<Event> {
        self.receiver
            .recv()
            .await
            .ok()
            .inspect(|event| self.waiting.received(event))
    }

    /// Like `next`, for a thread that has nothing else to do.
    pub fn next_blocking(&self) -> Option<Event> {
        self.receiver
            .recv_blocking()
            .ok()
            .inspect(|event| self.waiting.received(event))
    }
}

/// Which of the events that only say "look again" have not been received yet.
#[derive(Default)]
struct Waiting {
    screen: AtomicBool,
    title: AtomicBool,
    bell: AtomicBool,
}

impl Waiting {
    fn of(&self, event: &Event) -> Option<&AtomicBool> {
        match event {
            Event::Screen => Some(&self.screen),
            Event::Title => Some(&self.title),
            Event::Bell => Some(&self.bell),
            _ => None,
        }
    }

    fn received(&self, event: &Event) {
        if let Some(waiting) = self.of(event) {
            waiting.store(false, Ordering::Release);
        }
    }
}

/// Everyone who follows a terminal.
#[derive(Default)]
pub(crate) struct Followers(Mutex<Vec<(async_channel::Sender<Event>, Arc<Waiting>)>>);

impl Followers {
    pub fn add(&self) -> Events {
        let (sender, receiver) = async_channel::bounded(CAPACITY);
        let waiting = Arc::new(Waiting::default());
        lock(&self.0).push((sender, waiting.clone()));
        Events { receiver, waiting }
    }

    pub fn tell(&self, event: Event) {
        lock(&self.0).retain(|(sender, waiting)| {
            if waiting
                .of(&event)
                .is_some_and(|waiting| waiting.swap(true, Ordering::AcqRel))
            {
                return true;
            }
            match sender.force_send(event.clone()) {
                Ok(lost) => {
                    lost.inspect(|event| waiting.received(event));
                    true
                }
                Err(_) => false,
            }
        });
    }
}
