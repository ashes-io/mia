//! Service and window lose each other, and find each other again or not.

use std::{
    io::{self, Write as _},
    os::unix::net::UnixListener,
    path::Path,
    sync::mpsc,
    thread,
};

use mia_domain::*;
use mia_link::{Build, Presence, Service, Windows};
use serde_json::json;

use crate::{
    agent::PATIENCE,
    bench::{entries, new_id, text},
    house::{House, Sees, admit, build, frame, reach},
};

/// Something that nobody knows, so the engine says no.
fn pause() -> BotCommand {
    BotCommand::Pause {
        bot: new_id(),
        paused: true,
    }
}

#[test]
fn a_window_goes_on_where_it_was_once_the_service_is_back() {
    let house = House::new();
    let (session, actor) = house.bench.session();
    house.bench.say(session, "Count");
    actor.begins();
    actor.says("one");
    actor.says("two");
    house
        .bench
        .reads(session, |it| it.last() == Some(&text("two")));

    let (is_gone, gone) = mpsc::channel();
    let (is_back, back) = mpsc::channel();
    let back = std::sync::Mutex::new(back);
    let revive = move || {
        is_gone.send(()).unwrap();
        let back = back.lock().unwrap().recv_timeout(PATIENCE);
        back.map_err(io::Error::other)
    };
    let window = house.window_with(revive, |_, _| {});
    let presence = Sees::new(window.presence());
    assert_eq!(presence.next(), Presence::Here);
    let workbench = Sees::new(window.workbench());
    let talk = Sees::new(window.session(session));
    let mut said = entries(&talk.next());

    // The service is gone without a word, and its agents with it.
    let House {
        bench,
        windows,
        heard,
        run,
    } = house;
    drop(windows);
    gone.recv_timeout(PATIENCE).unwrap();
    assert_eq!(presence.next(), Presence::Gone);
    assert_eq!(window.send(pause()).wait(), Err(Refused::OutOfReach));
    // What is asked to be followed meanwhile is followed once the service is back.
    let later = Sees::new(window.workbench());
    drop((actor, heard));

    let bench = bench.restart();
    let (windows, _heard) = admit(run.path());
    windows.show(Ok(bench.engine.clone()));
    is_back.send(()).unwrap();
    assert_eq!(presence.next(), Presence::Here);
    let now = Ok(bench.now());
    workbench.until(|it| *it == now).unwrap();
    later.until(|it| *it == now).unwrap();
    assert_eq!(window.send(pause()).wait(), Err(Refused::Gone));

    bench.say(session, "Go on");
    let actor = bench.stage.enter();
    actor.begins();
    actor.says("three");
    talk.until(|news| {
        said.extend(entries(news));
        said.last() == Some(&text("three"))
    });
    assert_eq!(said, bench.transcript(session));
    let twos = said.iter().filter(|it| **it == text("two"));
    assert_eq!(twos.count(), 1);
}

#[test]
fn a_goodbye_is_the_end() {
    let house = House::new();
    let window = house.window_with(|| panic!("nobody has asked for that"), |_, _| {});
    let presence = Sees::new(window.presence());
    let workbench = Sees::new(window.workbench());
    presence.next();
    house.windows.goodbye();
    assert_eq!(presence.next(), Presence::Ended);
    while workbench.0.recv_timeout(PATIENCE).is_ok() {}
    assert!(workbench.is_over());
    assert!(Sees::new(window.workbench()).is_over());
    assert_eq!(window.send(pause()).wait(), Err(Refused::OutOfReach));
}

/// Lets in one window, takes what it asks first, and is gone in the middle of the answer.
fn breaks_off(run: &Path) -> thread::JoinHandle<()> {
    let listener = UnixListener::bind(run.join("window.sock")).unwrap();
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        let hello = json!({ "mia": build() }).to_string();
        socket.send(frame(0, hello.as_bytes())).unwrap();
        // Which build it is, what it wants to be, and its question.
        for _ in 0..3 {
            socket.read().unwrap();
        }
        // Eighteen bytes are promised, and eleven come: the number 1 and the beginning of an answer.
        let broken = [&[0x82, 18, 1, 0, 0, 0, 0, 0, 0, 0][..], b"{\"O"].concat();
        socket.get_mut().write_all(&broken).unwrap();
    })
}

#[test]
fn nobody_knows_whether_a_command_was_done_whose_answer_did_not_come() {
    let run = tempfile::tempdir().unwrap();
    let service = breaks_off(run.path());
    let (tries, tried) = mpsc::channel();
    let revive = move || tries.send(()).map_err(io::Error::other);
    let window = reach(run.path()).open_window(revive, |_, _| {}).unwrap();
    assert_eq!(window.send(pause()).wait(), Err(Refused::Unknown));
    service.join().unwrap();
    tried.recv_timeout(PATIENCE).unwrap();
}

#[test]
fn a_question_without_an_answer_has_done_nothing() {
    let run = tempfile::tempdir().unwrap();
    let service = breaks_off(run.path());
    let window = reach(run.path()).open_window(|| Ok(()), |_, _| {}).unwrap();
    assert_eq!(window.runs(new_id(), 1).wait(), Err(Refused::OutOfReach));
    service.join().unwrap();
}

#[test]
fn a_service_that_does_not_start_is_tried_again_when_the_user_wants_it() {
    let house = House::new();
    let (say, said) = mpsc::channel();
    let said = std::sync::Mutex::new(said);
    let revive = move || said.lock().unwrap().recv_timeout(PATIENCE).unwrap();
    let window = house.window_with(revive, |_, _| {});
    let presence = Sees::new(window.presence());
    presence.next();
    drop(house.windows);
    say.send(Err(io::Error::other("no space"))).unwrap();
    presence.until(|it| *it == Presence::Failed("no space".into()));
    assert_eq!(window.send(pause()).wait(), Err(Refused::OutOfReach));

    let (windows, _heard) = admit(house.run.path());
    windows.show(Ok(house.bench.engine.clone()));
    window.try_again();
    say.send(Ok(())).unwrap();
    presence.until(|it| *it == Presence::Here);
    assert_eq!(window.send(pause()).wait(), Err(Refused::Gone));

    // A window can be closed while its service is gone.
    drop(windows);
    say.send(Err(io::Error::other("no space"))).unwrap();
    presence.until(|it| *it == Presence::Failed("no space".into()));
    drop(window);
    assert!(presence.is_over());
}

#[test]
fn another_build_that_has_taken_over_is_named() {
    let house = House::new();
    let run = house.run.clone();
    let newer = || Build::from("newer".to_owned());
    let (sender, takes_over) = mpsc::channel();
    let revive = move || {
        let windows = Windows::admit(run.path(), newer(), |_| {})?;
        sender.send(windows).map_err(io::Error::other)
    };
    let window: Service = house.window_with(revive, |_, _| {});
    let presence = Sees::new(window.presence());
    drop(house.windows);
    presence.until(|it| *it == Presence::Replaced(newer()));
    let _newer = takes_over.recv_timeout(PATIENCE).unwrap();
    assert!(Sees::new(window.workbench()).is_over());
    assert_eq!(window.ask(json!(1)).wait(), Err(Refused::OutOfReach));
}
