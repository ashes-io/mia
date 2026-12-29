//! One run of the browser program, from its start to its end.

use std::{
    collections::HashMap,
    io,
    ops::Deref,
    path::PathBuf,
    process::Child,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak,
        atomic::{AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use mia_display::{Display, WindowId};
#[cfg(unix)]
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{Pid, PidfdFlags, pidfd_open},
};
use serde_json::{Value, json};

use crate::{
    Event, NoBrowser, PageId, Program, Refusal,
    downloads::Downloads,
    duties::auto_attach,
    events::{Followers, lock},
    program::{self, Started},
    protocol::{Link, Message, Reader, Writer},
    session::{Profile, Sessions},
    state::{Reply, State},
};

/// How long the browser may take for something that it can do at once. The machine may be busy.
pub const ANSWER: Duration = Duration::from_secs(10);

/// How long the program may take to start, and to end.
const START: Duration = Duration::from_secs(30);
const END: Duration = Duration::from_secs(5);

/// What outlives a run of the program.
pub struct House {
    /// Where everything is kept.
    pub folder: PathBuf,
    pub sessions: Sessions,
    pub followers: Followers,
    pub downloads: Downloads,
    pub last_page: AtomicU32,
}

pub struct Run {
    writer: Writer,
    pub display: Display,
    pub house: Arc<House>,
    state: Mutex<State>,
    /// Rings for those who wait for something in the state.
    changed: Condvar,
    /// What the browser calls the profiles in use.
    pub contexts: Mutex<HashMap<Profile, Option<String>>>,
    /// The windows by the numbers that the browser gives them.
    pub windows: Mutex<HashMap<i64, WindowId>>,
}

/// Room for one more page. The program does not end while one of these is held.
pub struct Place(Arc<Run>);

impl Run {
    /// Starts the program. It ends once it has no pages, no place for one is held any more, and
    /// the returned thread is then done.
    pub fn start(
        program: &Program,
        house: Arc<House>,
    ) -> Result<(Place, JoinHandle<()>), NoBrowser> {
        // The display is there before the program, and has nothing to tell before that.
        let known = Arc::new(OnceLock::<Weak<Self>>::new());
        let tell = {
            let known = known.clone();
            move |change| {
                if let Some(run) = known.get().and_then(Weak::upgrade) {
                    run.take_in(change);
                }
            }
        };
        let failed = |error: io::Error| NoBrowser::Failed {
            said: error.to_string(),
        };
        let (display, socket) = Display::open(tell).map_err(failed)?;
        house.downloads.prepare().map_err(failed)?;
        let Started {
            mut child,
            commands,
            messages,
        } = program.start(&house.folder, socket).map_err(failed)?;

        let run = Arc::new(Self {
            writer: Writer::new(commands),
            display,
            house,
            state: Mutex::default(),
            changed: Condvar::new(),
            contexts: Mutex::default(),
            windows: Mutex::default(),
        });
        let _ = known.set(Arc::downgrade(&run));
        run.change(|state| state.places = 1);
        let place = Place(run.clone());
        spawn("browser events", {
            let run = run.clone();
            move || run.listen(Reader::new(messages))
        });
        if let Err(refusal) = run.set_up() {
            let ended = run.state().gone;
            let _ = child.kill();
            let _ = child.wait();
            return Err(if ended {
                program::failure(&run.house.folder)
            } else {
                let said = match refusal {
                    // There is no page yet that could be to blame.
                    Refusal::Unresponsive => {
                        format!("It has not answered for {} seconds.", START.as_secs())
                    }
                    refusal => refusal.to_string(),
                };
                NoBrowser::Failed { said }
            });
        }
        let keeper = spawn("browser", move || run.keep(child));
        Ok((place, keeper))
    }

    fn set_up(&self) -> Result<(), Refusal> {
        let version = self.send(&None, "Browser.getVersion", json!({}));
        self.answer(version, START, |_| None)?;
        self.call(
            &None,
            "Target.setDiscoverTargets",
            json!({ "discover": true }),
        )?;
        self.call(&None, "Target.setAutoAttach", auto_attach())?;
        Ok(())
    }

    /// Sees the program through to its end.
    fn keep(&self, mut child: Child) {
        let died = self.until(Duration::MAX, |state| {
            state.leaving |= state.pages.is_empty() && state.places == 0;
            (state.gone || state.leaving).then_some(state.gone)
        });
        let died = died.unwrap_or(true);
        if !died {
            self.keep_cookies();
            self.post(&None, "Browser.close", json!({}));
        }
        if !ends_within(&mut child, END) {
            let _ = child.kill();
        }
        let _ = child.wait();
        program::forget_crashes(&self.house.folder);
        let owners = self.change(|state| {
            state.leaving = true;
            state.gone = true;
            let pages = std::mem::take(&mut state.pages);
            pages
                .into_values()
                .map(|page| page.owner)
                .collect::<Vec<_>>()
        });
        if died {
            self.house.followers.tell(Event::Died);
        }
        for owner in owners {
            self.house.followers.tell(Event::Pages(owner));
        }
    }

    /// Ends the program, whatever pages it has.
    pub fn leave(&self) {
        self.change(|state| state.leaving = true);
    }

    /// Keeps the program for one more page. `None` if it is about to end.
    pub fn place(self: &Arc<Self>) -> Option<Place> {
        let mut state = self.state();
        if state.leaving || state.gone {
            return None;
        }
        state.places += 1;
        Some(Place(self.clone()))
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Changes what is known and lets everyone who waits look again.
    pub fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let result = change(&mut self.state());
        self.changed.notify_all();
        result
    }

    /// Waits until `ready` finds what it looks for, which it does after every change.
    pub fn until<T>(
        &self,
        limit: Duration,
        mut ready: impl FnMut(&mut State) -> Option<T>,
    ) -> Result<T, Refusal> {
        let started = Instant::now();
        let mut state = self.state();
        loop {
            if let Some(found) = ready(&mut state) {
                return Ok(found);
            }
            if state.gone {
                return Err(Refusal::BrowserEnded);
            }
            let left = limit.saturating_sub(started.elapsed());
            if left.is_zero() {
                return Err(Refusal::Unresponsive);
            }
            let waited = self.changed.wait_timeout(state, left);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Sends a command whose answer is of no interest. Commands are carried out in the order in
    /// which they are sent.
    pub fn post(&self, link: &Link, method: &str, params: Value) {
        self.writer.send(link, method, params, |_| {});
    }

    /// Sends a command. The returned number is for `answer`.
    pub fn send(&self, link: &Link, method: &str, params: Value) -> u64 {
        self.send_for(Reply::Awaited, link, method, params)
    }

    pub fn send_for(&self, reply: Reply, link: &Link, method: &str, params: Value) -> u64 {
        self.writer.send(link, method, params, |id| {
            self.state().replies.insert(id, reply);
        })
    }

    /// Waits for the answer to a command, or until `interrupted` has a reason not to.
    pub fn answer(
        &self,
        id: u64,
        limit: Duration,
        interrupted: impl Fn(&State) -> Option<Refusal>,
    ) -> Result<Value, Refusal> {
        let answer = self.until(limit, |state| match state.replies.get(&id) {
            Some(Reply::Arrived(_)) => match state.replies.remove(&id) {
                Some(Reply::Arrived(result)) => Some(result.map_err(Refusal::Failed)),
                _ => None,
            },
            _ => interrupted(state).map(Err),
        });
        // Whatever still arrives is of no interest.
        self.state().replies.remove(&id);
        answer?
    }

    /// Sends a command and waits for its answer.
    pub fn call(&self, link: &Link, method: &str, params: Value) -> Result<Value, Refusal> {
        let id = self.send(link, method, params);
        self.answer(id, ANSWER, |_| None)
    }

    /// Waits for the answers to several commands.
    pub fn answers(&self, sent: Vec<u64>) -> Result<(), Refusal> {
        sent.into_iter()
            .try_for_each(|id| self.answer(id, ANSWER, |_| None).map(drop))
    }

    /// Takes in what the program reports until it is gone.
    fn listen(self: Arc<Self>, mut messages: Reader) {
        while let Some(message) = messages.next() {
            let task = match message {
                Message::Reply { id, result } => self.change(|state| state.reply(id, result)),
                Message::Event(link, event) => {
                    self.change(|state| state.hear(&link, event, || self.house.next_page()))
                }
            };
            if let Some(task) = task {
                self.carry_out(task);
            }
        }
        self.change(|state| state.gone = true);
    }
}

impl House {
    pub fn last_page(&self) -> PageId {
        PageId(self.last_page.load(Ordering::Relaxed))
    }

    fn next_page(&self) -> PageId {
        PageId(self.last_page.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

impl Deref for Place {
    type Target = Arc<Run>;

    fn deref(&self) -> &Arc<Run> {
        &self.0
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.change(|state| state.places -= 1);
    }
}

#[cfg(unix)]
fn ends_within(child: &mut Child, limit: Duration) -> bool {
    let limit = Timespec::try_from(limit).ok();
    let process = pidfd_open(Pid::from_child(child), PidfdFlags::empty());
    process.is_ok_and(|process| {
        let mut ended = [PollFd::new(&process, PollFlags::IN)];
        poll(&mut ended, limit.as_ref()).is_ok_and(|ready| ready > 0)
    })
}

#[cfg(windows)]
fn ends_within(child: &mut Child, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if child.try_wait().is_ok_and(|status| status.is_some()) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    let thread = thread::Builder::new().name(name.into()).spawn(work);
    thread.expect("the system has room for another thread")
}
