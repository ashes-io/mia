use std::{sync::mpsc, time::Instant};

use alacritty_terminal::{
    Term,
    event::Event as Report,
    vte::{self, ansi::Processor},
};

use crate::{
    events::Event,
    likeness::likeness,
    relay::{Relays, Said},
    status::{Observer, Signal, Status},
    terminal::{Listener, Shared, Size, config, lock},
};

/// Takes in what a program writes and keeps the screen up to date with it.
pub(crate) struct Reader {
    emulator: Processor,
    /// What the emulator reports while it reads.
    reports: mpsc::Receiver<Report>,
    /// Reads the same output as the emulator, for the signals the emulator does not know.
    observing: vte::Parser,
    observer: Observer,
    /// The beginning of a character or an escape sequence of which the rest is yet to come.
    begun: Vec<u8>,
    /// Everybody who shows the same terminal elsewhere.
    pub relays: Relays,
}

impl Reader {
    /// The reader for a new terminal, and the terminal.
    pub fn new(size: Size) -> (Self, Term<Listener>) {
        let (reports, reported) = mpsc::channel();
        let reader = Self {
            emulator: Processor::new(),
            reports: reported,
            observing: vte::Parser::new(),
            observer: Observer::default(),
            begun: Vec::new(),
            relays: Relays::default(),
        };
        (reader, Term::new(config(), &size, Listener(reports)))
    }

    /// Reads some output, and returns what the program is to be answered.
    pub fn read(&mut self, shared: &Shared, output: &[u8]) -> Vec<u8> {
        self.relays.tell(Said::Output(output));
        self.begun.extend(output);
        self.begun.drain(..unfinished(&self.begun));

        self.observing.advance(&mut self.observer, output);
        let mut answers = self.handle_signals(shared);
        self.emulator.advance(&mut *shared.term.lock(), output);
        // What the program draws as one update is shown once it is complete.
        if self.emulator.sync_bytes_count() < output.len() {
            shared.followers.tell(Event::Screen);
        }
        self.handle_reports(shared, &mut answers);
        answers
    }

    /// When an update that is not complete has taken too long.
    pub fn is_due_at(&self) -> Option<Instant> {
        self.emulator.sync_timeout().sync_timeout()
    }

    /// Shows what there is of an update that is not complete. Returns what the program is to be
    /// answered.
    pub fn flush(&mut self, shared: &Shared) -> Vec<u8> {
        let mut answers = Vec::new();
        if self.is_due_at().is_some() {
            self.emulator.stop_sync(&mut *shared.term.lock());
            self.relays.tell(Said::Flushed);
            shared.followers.tell(Event::Screen);
            self.handle_reports(shared, &mut answers);
        }
        answers
    }

    /// Output that makes a new terminal of the same size like this one.
    pub fn whole(&mut self, shared: &Shared) -> Vec<u8> {
        self.flush(shared);
        let mut whole = likeness(&mut shared.term.lock(), &self.observer);
        whole.extend(&self.begun);
        whole
    }

    /// The terminal has another size now.
    pub fn resized(&mut self, size: Size) {
        self.observer.forget_region();
        self.relays.tell(Said::Resized(size));
    }

    fn handle_signals(&mut self, shared: &Shared) -> Vec<u8> {
        let mut answers = Vec::new();
        for signal in std::mem::take(&mut self.observer.signals) {
            match signal {
                Signal::StatusQuery { bell } => {
                    let end = if bell { "\x07" } else { "\x1b\\" };
                    answers.extend(format!("\x1b]7501;?{end}").into_bytes());
                }
                Signal::Status(status) => {
                    let typed = lock(&shared.input).typed;
                    shared.set_status(status.map(|status| Status { typed, ..status }));
                }
                Signal::Notification { title, body } => {
                    let event = Event::Notification { title, body };
                    shared.followers.tell(event);
                }
                Signal::Prompt => shared.end_ongoing_status(),
                Signal::Reset => shared.set_status(None),
            }
        }
        answers
    }

    /// Answers and passes on what the emulator reported.
    fn handle_reports(&mut self, shared: &Shared, answers: &mut Vec<u8>) {
        while let Ok(report) = self.reports.try_recv() {
            let answer = match report {
                Report::PtyWrite(answer) => answer,
                Report::Title(title) => {
                    shared.set_title(Some(title));
                    continue;
                }
                Report::ResetTitle => {
                    shared.set_title(None);
                    continue;
                }
                Report::Bell => {
                    shared.followers.tell(Event::Bell);
                    continue;
                }
                Report::ClipboardStore(_, text) => {
                    shared.followers.tell(Event::Copy(text));
                    continue;
                }
                Report::ColorRequest(index, format) => {
                    let palette = *lock(&shared.palette);
                    format(palette.entry(index, shared.term.lock().colors()))
                }
                Report::TextAreaSizeRequest(format) => format(lock(&shared.size).window_size()),
                _ => continue,
            };
            answers.extend(answer.into_bytes());
        }
    }
}

/// Where the last escape sequence or character begins, if it is not complete, or else the end.
fn unfinished(output: &[u8]) -> usize {
    /// Notes that a sequence is complete.
    #[derive(Default)]
    struct Probe(bool);
    impl vte::Perform for Probe {
        fn print(&mut self, _: char) {
            self.0 = true;
        }
        fn csi_dispatch(&mut self, _: &vte::Params, _: &[u8], _: bool, _: char) {
            self.0 = true;
        }
        fn esc_dispatch(&mut self, _: &[u8], _: bool, _: u8) {
            self.0 = true;
        }
        fn osc_dispatch(&mut self, _: &[&[u8]], _: bool) {
            self.0 = true;
        }
        fn terminated(&self) -> bool {
            self.0
        }
    }

    if let Some(escape) = output.iter().rposition(|byte| *byte == b'\x1b') {
        let mut probe = Probe::default();
        let _ = vte::Parser::new().advance_until_terminated(&mut probe, &output[escape..]);
        if !probe.0 {
            return escape;
        }
    }
    let last = output.len().saturating_sub(3)..output.len();
    let mut begins = last.filter(|place| {
        let read = str::from_utf8(&output[*place..]);
        read.is_err_and(|it| it.valid_up_to() == 0 && it.error_len().is_none())
    });
    begins.next().unwrap_or(output.len())
}
