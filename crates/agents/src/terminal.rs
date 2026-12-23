//! Agents that show their own interface on a terminal.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use mia_domain::{Dialog, InputId, Inquiry, InquiryId, Outcome, Signal, Subject, Update};
use mia_terminal::{Event, Key, Need, State as Declared, Status, Terminal, Typed};

use crate::{Author, Input, reporter::Reporter};

/// How long an agent may take to end once it is asked to.
const GRACE: Duration = Duration::from_secs(5);

/// Gives the agent a text that is not the user's, without typing it. False if that is not
/// possible now, and then [`Pane::deliver`] is to be called when it is.
pub type Mail = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// The interface of an agent that declares its state to the terminal with OSC 7501.
///
/// What it declares becomes signals and inquiries. What is sent to it waits until it rests:
/// nothing reaches a running turn, so nothing can start another one right after the user has
/// stopped that turn. The adapter adds what its agent says by other ways.
pub struct Pane {
    terminal: Arc<Terminal>,
    reporter: Reporter,
    mail: Mail,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    reading: Reading,
    rest: Rest,
    waiting: VecDeque<Input>,
    /// Given to the agent, which has not begun with it yet.
    given: Option<InputId>,
    /// How much the user had typed when the box they type in was last known to be empty.
    empty: Option<Typed>,
}

/// Whether the agent has nothing to do until it is given something.
#[derive(Default, PartialEq)]
enum Rest {
    #[default]
    No,
    Declared,
    /// It does not say so, but goes on declaring that it works.
    Silent,
}

impl Pane {
    /// Follows the program on this terminal until it ends.
    pub fn open(terminal: Arc<Terminal>, reporter: Reporter, mail: Mail) -> Arc<Self> {
        let events = terminal.subscribe();
        let pane = Arc::new(Self {
            terminal,
            reporter,
            mail,
            state: Mutex::new(State {
                empty: Some(Typed::default()),
                ..State::default()
            }),
        });
        let following = pane.clone();
        thread::spawn(move || {
            let pane = following;
            // It may have declared something, and even ended, before anyone followed it.
            if let Some(status) = pane.terminal.status() {
                pane.declared(Some(status));
            }
            while pane.terminal.exit().is_none()
                && let Some(event) = events.next_blocking()
            {
                if let Event::Status(status) = event {
                    pane.declared(status);
                }
            }
            pane.terminal.wait();
            pane.tell(Update::Signal(Signal::Exited));
        });
        pane
    }

    pub fn tell(&self, update: Update) {
        self.reporter.tell(update);
    }

    /// Gives the agent something once it rests. The user's words are typed for them, as long as
    /// they have nothing half-typed there.
    pub fn send(&self, input: Input) {
        let mut state = self.state();
        state.waiting.push_back(input);
        self.give(&mut state);
    }

    /// Tries again to give the agent what waits for it.
    pub fn deliver(&self) {
        self.give(&mut self.state());
    }

    /// Presses Escape if the agent is at work or asks something, and drops what waits. Whether
    /// there was anything to stop.
    pub fn interrupt(&self) -> bool {
        let mut state = self.state();
        state.waiting.clear();
        let is_busy = state.reading.works || state.reading.asked.is_some();
        if is_busy && let Some(hold) = self.terminal.hold_input() {
            hold.press(Key::Escape);
        }
        is_busy
    }

    /// The agent has begun to work, if it was not known yet because of
    /// [`rest_silently`](Self::rest_silently).
    pub fn begin(&self) {
        let mut state = self.state();
        if state.rest == Rest::Silent {
            state.reading.works = true;
            self.leave_rest(&mut state, self.terminal.typed());
            self.tell(Update::Signal(Signal::Working));
        }
    }

    /// The turn is over, although the agent goes on declaring that it works, because something
    /// it has started still runs.
    pub fn rest_silently(&self) {
        let mut state = self.state();
        state.reading.works = false;
        state.rest = Rest::Silent;
        self.tell(Update::Signal(Signal::Ended(Outcome::Completed)));
        self.give(&mut state);
    }

    /// The user goes to another conversation. When the agent comes to rest there, nobody has
    /// stopped it.
    pub fn turn_away(&self) {
        self.state().reading.turned_away = true;
    }

    /// Ends the program without waiting for it.
    pub fn close(&self) {
        self.terminal.stop(GRACE);
    }

    fn declared(&self, status: Option<Status>) {
        let mut state = self.state();
        let declared = status.as_ref().map(|status| status.state);
        if state.rest == Rest::Silent && declared == Some(Declared::Working) {
            return;
        }
        let updates = state.reading.read(status.as_ref());
        match (declared, status) {
            (Some(Declared::Working), Some(status)) => self.leave_rest(&mut state, status.typed),
            (None | Some(Declared::Blocked(_)), _) => state.rest = Rest::No,
            _ => state.rest = Rest::Declared,
        }
        if updates.contains(&Update::Signal(Signal::Ended(Outcome::Interrupted))) {
            state.waiting.clear();
            // An agent may put a prompt that was stopped early back into the box.
            state.empty = None;
        }
        updates.into_iter().for_each(|update| self.tell(update));
        self.give(&mut state);
    }

    fn leave_rest(&self, state: &mut State, typed: Typed) {
        let rested = std::mem::take(&mut state.rest) != Rest::No;
        if let Some(id) = state.given.take() {
            self.tell(Update::Taken(id));
        } else if rested {
            // The user has pressed Enter.
            state.empty = Some(typed);
        }
    }

    fn give(&self, state: &mut State) {
        if state.rest == Rest::No || state.given.is_some() {
            return;
        }
        let given = state.waiting.iter().position(|input| match input.author {
            Author::User => self.type_in(&input.text, state.empty),
            Author::Other => (self.mail)(&input.text),
        });
        let given = given.and_then(|nth| state.waiting.remove(nth));
        state.given = given.map(|input| input.id);
    }

    fn type_in(&self, words: &str, empty: Option<Typed>) -> bool {
        let Some(hold) = self.terminal.hold_input() else {
            return false;
        };
        let is_empty = empty.is_some_and(|moment| !self.terminal.typed_since(moment));
        if !is_empty || hold.paste(words).is_err() {
            return false;
        }
        hold.press(Key::Enter);
        true
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Reads what a program declares, one status after the other.
#[derive(Default)]
struct Reading {
    /// It works, or would if the user answered it.
    works: bool,
    /// It works only to go to another conversation.
    turned_away: bool,
    asked: Option<InquiryId>,
    count: u32,
}

impl Reading {
    fn read(&mut self, status: Option<&Status>) -> Vec<Update> {
        let before = self.asked.take().map(Update::Withdrawn);
        let worked = std::mem::take(&mut self.works);
        let next = status.map(|status| {
            let words = status.message.clone();
            self.works = match status.state {
                Declared::Working => true,
                // It can also ask when it has nothing else to do.
                Declared::Blocked(_) => worked,
                _ => false,
            };
            let turned_away = !self.works && std::mem::take(&mut self.turned_away);
            Update::Signal(match status.state {
                Declared::Blocked(need) => return Update::Asking(self.inquiry(need, words)),
                Declared::Working => Signal::Working,
                Declared::Done => Signal::Ended(Outcome::Completed),
                Declared::Error => Signal::Ended(Outcome::Failed {
                    reason: words.unwrap_or_default(),
                    retry_at: None,
                }),
                // Work that was done or had failed would have been declared so.
                Declared::Idle if worked && !turned_away => Signal::Ended(Outcome::Interrupted),
                Declared::Idle => Signal::Ready,
            })
        });
        // The last question goes only now, so that the agent does not seem to work between two.
        next.into_iter().chain(before).collect()
    }

    fn inquiry(&mut self, need: Option<Need>, words: Option<String>) -> Inquiry {
        self.count += 1;
        let id = InquiryId(self.count.to_string());
        self.asked = Some(id.clone());
        let dialog = match need {
            Some(Need::Permission) => Dialog::Approval,
            Some(Need::Question | Need::SignIn) | None => Dialog::Question,
        };
        Inquiry {
            id,
            subject: Subject::Elsewhere { dialog, words },
        }
    }
}

#[cfg(test)]
mod tests {
    use mia_domain::Outcome::*;

    use super::*;

    fn status(state: Declared) -> Option<Status> {
        Some(Status {
            state,
            app: None,
            title: None,
            message: Some("words".into()),
            progress: None,
            typed: Typed::default(),
        })
    }

    fn asking(id: &str, dialog: Dialog) -> Update {
        Update::Asking(Inquiry {
            id: InquiryId(id.into()),
            subject: Subject::Elsewhere {
                dialog,
                words: Some("words".into()),
            },
        })
    }

    fn withdrawn(id: &str) -> Update {
        Update::Withdrawn(InquiryId(id.into()))
    }

    /// Has these states declared one after the other, and compares what each is read as.
    #[track_caller]
    fn check<const N: usize>(declared: [(Option<Declared>, Vec<Update>); N]) {
        let mut reading = Reading::default();
        for (nth, (state, expected)) in declared.into_iter().enumerate() {
            let status = state.and_then(status);
            assert_eq!(reading.read(status.as_ref()), expected, "number {nth}");
        }
    }

    #[test]
    fn work_that_neither_was_done_nor_failed_was_interrupted() {
        let failed = Failed {
            reason: "words".into(),
            retry_at: None,
        };
        let works = || {
            (
                Some(Declared::Working),
                vec![Update::Signal(Signal::Working)],
            )
        };
        let rests = |state, signal| (Some(state), vec![Update::Signal(signal)]);
        check([
            rests(Declared::Idle, Signal::Ready),
            works(),
            rests(Declared::Done, Signal::Ended(Completed)),
            works(),
            rests(Declared::Error, Signal::Ended(failed)),
            // Typing may turn a result into rest.
            rests(Declared::Idle, Signal::Ready),
            works(),
            rests(Declared::Idle, Signal::Ended(Interrupted)),
            rests(Declared::Idle, Signal::Ready),
        ]);
    }

    #[test]
    fn going_to_another_conversation_interrupts_nothing() {
        let mut reading = Reading {
            turned_away: true,
            ..Reading::default()
        };
        // This was declared before, but arrives later than what tells of the other conversation.
        let mut read = |state| reading.read(status(state).as_ref());
        read(Declared::Working);
        assert_eq!(read(Declared::Idle), [Update::Signal(Signal::Ready)]);
        read(Declared::Working);
        let stopped = Update::Signal(Signal::Ended(Interrupted));
        assert_eq!(read(Declared::Idle), [stopped]);
    }

    #[test]
    fn a_question_is_open_until_the_program_declares_something_else() {
        let permission = Some(Declared::Blocked(Some(Need::Permission)));
        let question = Some(Declared::Blocked(Some(Need::Question)));
        check([
            (permission, vec![asking("1", Dialog::Approval)]),
            (
                question,
                vec![asking("2", Dialog::Question), withdrawn("1")],
            ),
            (
                Some(Declared::Working),
                vec![Update::Signal(Signal::Working), withdrawn("2")],
            ),
        ]);
    }

    #[test]
    fn asking_is_no_work_if_the_program_was_at_rest() {
        let ended = || vec![Update::Signal(Signal::Ended(Completed))];
        check([
            (Some(Declared::Done), ended()),
            (
                Some(Declared::Blocked(None)),
                vec![asking("1", Dialog::Question)],
            ),
            (
                Some(Declared::Idle),
                vec![Update::Signal(Signal::Ready), withdrawn("1")],
            ),
        ]);
    }

    #[test]
    fn a_program_that_asks_before_it_starts_has_not_worked() {
        check([
            (
                Some(Declared::Blocked(Some(Need::Permission))),
                vec![asking("1", Dialog::Approval)],
            ),
            (None, vec![withdrawn("1")]),
            (Some(Declared::Idle), vec![Update::Signal(Signal::Ready)]),
        ]);
    }
}
