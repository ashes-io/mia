//! Waits for many things at once and says each to the window when it has come.

use std::{
    future::poll_fn,
    io,
    pin::{Pin, pin},
    sync::{Arc, mpsc},
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
};

use crate::frames::{Frame, Number, Voice};

/// Waits for what the window has asked for under one number, and says it.
pub type Errand = Pin<Box<dyn Future<Output = ()> + Send>>;

/// The errands for one window. They are done on one thread, which is also the only one that
/// writes to the window: while that does not read, everything waits.
pub struct Errands {
    tasks: mpsc::Sender<Task>,
    thread: Thread,
}

enum Task {
    /// Takes the place of the one with the same number.
    Begin(Number, Errand),
    Drop(Number),
    Say(Frame),
    PassOn(Vec<u8>),
    /// Says what has come up to now, then this, and hangs up.
    Leave(Frame),
    Stop,
}

impl Errands {
    pub fn new(voice: Arc<Voice>) -> io::Result<Self> {
        let (tasks, taken) = mpsc::channel();
        let thread = thread::Builder::new().name("window".into());
        let thread = thread.spawn(move || run(&taken, &voice))?;
        Ok(Self {
            tasks,
            thread: thread.thread().clone(),
        })
    }

    pub fn begin(&self, number: Number, errand: Errand) {
        self.give(Task::Begin(number, errand));
    }

    pub fn drop(&self, number: Number) {
        self.give(Task::Drop(number));
    }

    pub fn say(&self, frame: Frame) {
        self.give(Task::Say(frame));
    }

    /// What the listening end has to [answer](crate::frames::Frames::answer_through).
    pub fn pass_on(&self, answer: &[u8]) {
        self.give(Task::PassOn(answer.to_vec()));
    }

    pub fn leave(&self, last: Frame) {
        self.give(Task::Leave(last));
    }

    fn give(&self, task: Task) {
        // Nobody takes it once the window has left.
        let _ = self.tasks.send(task);
        self.thread.unpark();
    }
}

impl Drop for Errands {
    fn drop(&mut self) {
        self.give(Task::Stop);
    }
}

/// Waits for either, and leaves the other one to be waited for again. The first one goes first.
pub async fn either<A, B>(
    one: impl Future<Output = A>,
    other: impl Future<Output = B>,
) -> Result<A, B> {
    let (mut one, mut other) = (pin!(one), pin!(other));
    poll_fn(|context| match one.as_mut().poll(context) {
        Poll::Ready(it) => Poll::Ready(Ok(it)),
        Poll::Pending => other.as_mut().poll(context).map(Err),
    })
    .await
}

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn run(tasks: &mpsc::Receiver<Task>, voice: &Voice) {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut errands = Vec::<(Number, Errand)>::new();
    let mut last = None;
    loop {
        for task in tasks.try_iter() {
            match task {
                Task::Begin(number, errand) => {
                    errands.retain(|(it, _)| *it != number);
                    errands.push((number, errand));
                }
                Task::Drop(number) => errands.retain(|(it, _)| *it != number),
                Task::Say(frame) => voice.send(&frame),
                Task::PassOn(answer) => voice.pass_on(&answer),
                Task::Leave(frame) => last = Some(frame),
                Task::Stop => return,
            }
        }
        // There are few, so all of them are asked whenever something has come for one.
        errands.retain_mut(|(_, errand)| errand.as_mut().poll(&mut context).is_pending());
        if let Some(frame) = last.take() {
            voice.send(&frame);
            voice.hang_up();
        }
        thread::park();
    }
}
