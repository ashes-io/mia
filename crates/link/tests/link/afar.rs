//! A window at the end of a long and thin line.

use std::{
    io::{self, Read as _, Write as _},
    net::Shutdown,
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use mia_domain::*;
use tempfile::TempDir;

use crate::{
    bench::{entries, new_id, text},
    house::{House, Sees, reach, sees_the_same},
    pages::{BLUE, SIZE, is, open, site},
};

/// How long everything takes from one end to the other, and how much fits through in a second.
const DELAY: Duration = Duration::from_millis(80);
const WIDTH: f64 = 1e6;

/// Another way to the service that listens in this folder.
fn line_to(run: &Path) -> TempDir {
    let end = tempfile::tempdir().unwrap();
    let listener = UnixListener::bind(end.path().join("window.sock")).unwrap();
    let socket = run.join("window.sock");
    thread::spawn(move || -> io::Result<()> {
        for window in listener.incoming() {
            let (window, service) = (window?, UnixStream::connect(&socket)?);
            leads(window.try_clone()?, service.try_clone()?);
            leads(service, window);
        }
        Ok(())
    });
    end
}

fn leads(mut from: UnixStream, mut to: UnixStream) {
    // What is on its way. The line takes no more than that.
    let (begins, ends) = mpsc::sync_channel(20);
    thread::spawn(move || {
        let mut piece = [0; 4096];
        while let Ok(length @ 1..) = from.read(&mut piece) {
            if begins
                .send((Instant::now(), piece[..length].to_vec()))
                .is_err()
            {
                break;
            }
        }
    });
    thread::spawn(move || {
        for (begun, piece) in ends {
            thread::sleep((begun + DELAY).saturating_duration_since(Instant::now()));
            thread::sleep(Duration::from_secs_f64(piece.len() as f64 / WIDTH));
            if to.write_all(&piece).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Both);
    });
}

#[test]
fn a_window_far_away_sees_and_does_the_same_a_little_later() {
    let house = House::new();
    let (session, actor) = house.bench.session();
    house.bench.say(session, "Count");
    actor.begins();
    let long = "x".repeat(200_000);
    actor.says(&long);
    let line = line_to(house.run.path());
    let nobody = || Err(io::Error::other("nobody does that"));
    let caller = reach(line.path()).as_from_afar();
    let window = caller.open_window(nobody, |_, _| {}).unwrap();
    sees_the_same(&window, &house.bench);
    let talk = Sees::new(window.session(session));
    talk.until(|news| entries(news).contains(&text(&long)));

    let begun = Instant::now();
    let answers =
        [new_id(), new_id()].map(|bot| window.send(BotCommand::Pause { bot, paused: true }));
    assert!(begun.elapsed() < DELAY, "nobody waits for what goes out");
    for answer in answers {
        assert_eq!(answer.wait(), Err(Refused::Gone));
    }
    assert!(begun.elapsed() >= DELAY * 2);

    let page = open(&window, session, &site());
    let (_view, screens) = window.view(page, SIZE);
    Sees::new(screens).until(|screen| is(screen, SIZE, BLUE));
}
