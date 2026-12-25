//! A disk without room. The test fills the container's shared memory, which the other tests use
//! too, so it is a program of its own.

use std::{
    fs::{self, File},
    io::Write as _,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use mia_browser::Browser;
use mia_domain::{Command, Refused};
use mia_engine::{Engine, World};
use serde_json::json;

#[test]
fn what_cannot_be_saved_is_neither_shown_nor_lost() {
    let folder = tempfile::tempdir_in("/dev/shm").unwrap();
    let engine = Engine::start(World {
        data: folder.path().join("mia"),
        run: folder.path().join("run"),
        program: "/mia".into(),
        agents: Vec::new(),
        browser: Arc::new(Browser::new(folder.path().join("browser"))),
        environment: Vec::new(),
        keyring: Arc::new(mia_engine::MemoryKeyring::new()),
        listens_in: false,
        clock: Box::new(jiff::Timestamp::now),
    });
    let engine = engine.unwrap();
    let mut follower = engine.workbench();
    let (sender, news) = mpsc::channel();
    thread::spawn(move || {
        while let Some(workbench) = follower.next_blocking() {
            let _ = sender.send(workbench);
        }
    });
    news.recv().unwrap();

    let filler = folder.path().join("filler");
    let mut file = File::create(&filler).unwrap();
    while file.write_all(&[0; 4096]).is_ok() {}
    let name = String::from("window");
    let value = json!("x".repeat(100_000));
    let command = Command::Set { name, value };
    let refused = engine.send(command).wait();
    assert!(matches!(refused, Err(Refused::NotSaved(_))), "{refused:?}");
    assert!(news.recv_timeout(Duration::from_millis(200)).is_err());

    drop(file);
    fs::remove_file(filler).unwrap();
    let saved = news.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(saved.settings.contains_key("window"));
}
