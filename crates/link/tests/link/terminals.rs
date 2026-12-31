//! The terminals of sessions, as windows see and use them.

use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use mia_domain::*;
use mia_link::Service;
use mia_terminal::{Key, Scroll, Size, Terminal};

use crate::{
    agent::PATIENCE,
    house::{House, Sees},
};

impl House {
    /// A session in which a script runs on the terminal in place of an agent.
    fn runs(&self, script: &'static str) -> SessionId {
        let project = self.bench.project("work", true);
        let new = NewSession {
            mode: Some(Mode::Terminal),
            ..self.bench.new_session(project)
        };
        let session = new.id;
        self.bench.stage.run_next(script);
        self.bench.does(SessionCommand::Start(new));
        session
    }
}

/// The terminal of a session as a window has it.
#[track_caller]
fn terminal(window: &Service, session: SessionId) -> (Arc<Terminal>, Sees<mia_engine::News>) {
    let talk = Sees::new(window.session(session));
    let terminal = talk.until(|news| news.terminal.is_some()).terminal.unwrap();
    (terminal, talk)
}

/// Rings whenever something happens in a terminal.
fn bell(terminal: &Terminal) -> Receiver<()> {
    let events = terminal.subscribe();
    let (ring, bell) = mpsc::channel();
    thread::spawn(move || while events.next_blocking().is_some() && ring.send(()).is_ok() {});
    bell
}

/// Waits until the last line is this one.
#[track_caller]
fn ends_with(terminal: &Terminal, line: &str) {
    comes_to(terminal, &bell(terminal), line);
}

#[track_caller]
fn comes_to(terminal: &Terminal, bell: &Receiver<()>, line: &str) {
    let end = Instant::now() + PATIENCE;
    let text = || terminal.screen().text();
    while text().lines().last() != Some(line) {
        let left = end.saturating_duration_since(Instant::now());
        if bell.recv_timeout(left).is_err() {
            assert_eq!(text().lines().last(), Some(line), "nothing happens");
        }
    }
}

#[test]
fn a_window_shows_and_uses_the_terminal_of_a_session() {
    let house = House::new();
    let window = house.window();
    let session = house.runs("seq 100; read word; echo got $word; read word; stty size; read word");
    let (first, _talk) = terminal(&window, session);
    ends_with(&first, "100");
    first.type_text("好 word");
    first.press(&Key::Enter.into());
    ends_with(&first, "got 好 word");

    // Whoever comes late sees all of it, and looks around alone.
    let late = house.window();
    let (second, talk) = terminal(&late, session);
    ends_with(&second, "got 好 word");
    second.scroll(Scroll::Top);
    assert!(second.screen().text().starts_with("1\n2\n"));
    assert_eq!(first.screen().scrolled, 0);

    let size = Size {
        columns: 60,
        lines: 20,
        ..Size::default()
    };
    second.resize(size);
    second.press(&Key::Enter.into());
    ends_with(&first, "20 60");
    ends_with(&second, "20 60");
    assert_eq!((first.size(), second.size()), (size, size));

    first.press(&Key::Enter.into());
    talk.until(|news| news.terminal.is_none());
}

#[test]
fn a_session_that_starts_again_has_another_terminal() {
    let house = House::new();
    let window = house.window();
    let session = house.runs("echo one; read word");
    let (first, talk) = terminal(&window, session);
    ends_with(&first, "one");
    first.press(&Key::Enter.into());
    talk.until(|news| news.terminal.is_none());
    house.bench.stage.run_next("echo two; read word");
    house.bench.does(SessionCommand::Resume(session));
    let again = talk.until(|news| news.terminal.is_some()).terminal.unwrap();
    ends_with(&again, "two");
    assert!(!Arc::ptr_eq(&first, &again));
}

/// From a key until its character is on the screen, with the link and without it.
#[test]
fn a_key_is_echoed_in_a_window_about_as_fast_as_in_the_service() {
    let house = House::new();
    let window = house.window();
    let session = house.runs("stty raw -echo; echo; printf ready; cat");
    let (over_the_link, _talk) = terminal(&window, session);
    ends_with(&over_the_link, "ready");
    let here = house.bench.terminal(session);
    let median = |terminal: &Terminal| {
        let bell = bell(terminal);
        let mut line = terminal.screen().text().lines().last().unwrap().to_owned();
        let mut times: Vec<_> = ('a'..='u')
            .map(|letter| {
                line.push(letter);
                let begun = Instant::now();
                terminal.type_text(&letter.to_string());
                comes_to(terminal, &bell, &line);
                begun.elapsed()
            })
            .collect();
        times.sort();
        times[times.len() / 2]
    };
    let there = median(&over_the_link);
    // The window can have shown the last letter first.
    ends_with(&here, "readyabcdefghijklmnopqrstu");
    let here = median(&here);
    println!("{here:?} without the link, {there:?} with it");
    assert!(there < here * 3 + Duration::from_millis(10));
}
