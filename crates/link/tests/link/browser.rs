//! The browser's program, which a window can look for and have downloaded.

use std::{
    io::{self, BufRead as _, BufReader, Write as _},
    net::{TcpListener, TcpStream},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use mia_browser::{DownloadError, Fetched, NoBrowser};
use mia_domain::Refused;
use mia_engine::Follower;
use mia_link::Service;
use serde_json::json;

use crate::{
    agent::PATIENCE,
    house::{House, Sees},
};

const SIZE: usize = 1_000_000;

/// A server that offers a browser of which only the first half ever comes. It rings when a
/// download begins, with `true`, and when it is given up.
struct Mirror {
    index: String,
    downloads: Receiver<bool>,
}

impl Mirror {
    fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (sender, downloads) = mpsc::channel();
        let index = format!("{address}/index.json");
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (address, sender) = (address.clone(), sender.clone());
                thread::spawn(move || serve(&stream?, &address, &sender));
            }
        });
        Self { index, downloads }
    }

    #[track_caller]
    fn hears(&self) -> bool {
        self.downloads.recv_timeout(PATIENCE).unwrap()
    }
}

fn serve(stream: &TcpStream, address: &str, downloads: &Sender<bool>) -> io::Result<()> {
    let (mut reader, mut writer) = (BufReader::new(stream), stream);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    while reader.read_line(&mut String::new())? > 2 {}
    if request.contains("index.json") {
        let chrome = ["linux64", "linux-arm64"]
            .map(|platform| json!({"platform": platform, "url": format!("{address}/chrome.zip")}));
        let stable = json!({"version": "9.0.10.1", "downloads": {"chrome": chrome}});
        let index = json!({"channels": {"Stable": stable}}).to_string();
        let length = index.len();
        return write!(
            writer,
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{index}"
        );
    }
    write!(writer, "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\n\r\n")?;
    writer.write_all(&vec![0; SIZE / 2])?;
    let _ = downloads.send(true);
    // This comes to an end when the other side hangs up.
    let _ = io::copy(&mut reader, &mut io::sink());
    let _ = downloads.send(false);
    Ok(())
}

/// Whether something of the browser has come.
fn is_under_way(it: &Result<Fetched, Refused>) -> bool {
    matches!(it, Ok(Fetched::Part { total, .. }) if *total == SIZE as u64)
}

#[test]
fn a_window_learns_which_browser_there_is_and_what_keeps_a_newer_one_away() {
    let house = House::new();
    let window = house.window();
    let programs = house.bench.engine.browser().programs();
    let missing = "/no/such/browser";
    programs.choose(Some(missing.into()));
    let found = window.browser_program().wait().unwrap();
    assert_eq!(found, Err(NoBrowser::ChosenMissing(missing.into())));

    programs.use_mirror(Some("http://127.0.0.1:1/index.json".into()));
    let newer = window.newer_browser().wait().unwrap();
    assert!(matches!(newer, Err(DownloadError::Unreachable(_))));
    let download = Sees::new(window.download_browser());
    let over = download.next().unwrap();
    assert!(matches!(
        over,
        Fetched::Done(Err(DownloadError::Unreachable(_)))
    ));
    assert!(download.is_over());

    // Another try is another download.
    let mirror = Mirror::open();
    programs.use_mirror(Some(mirror.index.clone()));
    assert_eq!(window.newer_browser().wait().unwrap(), Ok(None));
    let download = Sees::new(window.download_browser());
    download.until(is_under_way).unwrap();
}

#[test]
fn a_download_belongs_to_all_windows_and_outlives_them() {
    let house = House::new();
    let mirror = Mirror::open();
    let programs = house.bench.engine.browser().programs();
    programs.choose(Some("/no/such/browser".into()));
    programs.use_mirror(Some(mirror.index.clone()));

    let first = house.window();
    let mut follower = first.download_browser();
    assert!(mirror.hears());
    until_under_way(&mut follower);
    drop(first);
    house.closes();

    let (second, third) = (house.window(), house.window());
    let mut follower = second.download_browser();
    until_under_way(&mut follower);
    let mut other = third.download_browser();
    until_under_way(&mut other);
    drop(other);
    hears_what_nobody_follows(&third);
    assert!(mirror.downloads.try_recv().is_err(), "it is still wanted");

    drop(follower);
    hears_what_nobody_follows(&second);
    assert!(!mirror.hears(), "nobody wants it any more");
}

#[track_caller]
fn until_under_way(download: &mut Follower<Result<Fetched, Refused>>) {
    while !is_under_way(&download.next_blocking().expect("it goes on")) {}
}

/// The service hears of it with the next question, so the one after that comes too late.
fn hears_what_nobody_follows(window: &Service) {
    for _ in 0..2 {
        window.browser_program().wait().unwrap().unwrap_err();
    }
}
