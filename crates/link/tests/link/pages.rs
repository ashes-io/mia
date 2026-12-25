//! Pages of the browser, which runs in the service, in front of a window.

use std::{
    io::{self, BufRead as _, BufReader, Write as _},
    net::{TcpListener, TcpStream},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use mia_browser::{
    Action, Button, Control, Event, Go, Input, Modifiers, NoBrowser, Page, PageId, Point, Pointer,
    Refusal, Screen, Size,
};
use mia_domain::SessionId;
use mia_link::{Browsing, Service};

use crate::{
    agent::PATIENCE,
    bench::new_id,
    house::{House, Sees, admit},
};

pub const SIZE: Size = Size {
    width: 400,
    height: 300,
    scale: 1.0,
};

/// A page that is blue until somebody presses it, and one that never stands still.
pub fn site() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            thread::spawn(move || serve(&stream?));
        }
    });
    address
}

fn serve(mut stream: &TcpStream) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    while reader.read_line(&mut String::new())? > 2 {}
    let script = if request.contains("/moving") {
        "let n = 0; const draw = () => { \
         document.body.style.background = `rgb(${n % 256}, ${n * 7 % 256}, 99)`; \
         n++; requestAnimationFrame(draw) }; draw()"
    } else {
        "onmousedown = () => document.body.style.background = '#208040'"
    };
    let page = format!(
        "<!doctype html><title>Blue</title><body style='margin:0;height:100vh;cursor:pointer;background:#102030'><script>{script}</script>"
    );
    let length = page.len();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\nContent-Length: {length}\r\n\r\n{page}"
    )
}

#[track_caller]
pub fn open(window: &Service, session: SessionId, address: &str) -> PageId {
    let opened = window.open_page(session, Some(address.into())).wait();
    opened.unwrap().unwrap()
}

/// Whether all of the page has this size and color, which is given as red, green and blue.
pub fn is(screen: &Screen, size: Size, [red, green, blue]: [u8; 3]) -> bool {
    screen.picture.as_ref().is_some_and(|picture| {
        let scaled = |length: u32| (f64::from(length) * size.scale) as u32;
        (picture.width, picture.height) == (scaled(size.width), scaled(size.height))
            && picture.pixels.len() == (picture.width * picture.height * 4) as usize
            && picture
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [blue, green, red, 255])
    })
}

pub const BLUE: [u8; 3] = [0x10, 0x20, 0x30];
pub const GREEN: [u8; 3] = [0x20, 0x80, 0x40];

#[test]
fn a_page_is_seen_and_used_in_a_window() {
    let house = House::new();
    let window = house.window();
    let session = new_id();
    let browsing = Sees::new(window.browsing());
    assert_eq!(browsing.next(), Browsing::default());
    let page = open(&window, session, &site());
    let is_there = |it: &Page| it.id == page && it.title == "Blue";
    browsing.until(|it| it.pages.len() == 1 && it.pages[&session].iter().any(is_there));

    let (view, screens) = window.view(page, SIZE);
    let screens = Sees::new(screens);
    screens.until(|screen| is(screen, SIZE, BLUE));
    let does = |pointer| {
        let middle = Point { x: 200.0, y: 150.0 };
        view.input(Input::Pointer(middle, pointer, Modifiers::default()));
    };
    does(Pointer::Move);
    screens.until(|screen| screen.cursor == "pointer" && is(screen, SIZE, BLUE));
    does(Pointer::Press(Button::Left));
    screens.until(|screen| is(screen, SIZE, GREEN));
    let dense = Size { scale: 2.0, ..SIZE };
    view.resize(dense);
    screens.until(|screen| is(screen, dense, GREEN));
    let large = Size {
        width: 640,
        height: 480,
        ..dense
    };
    view.resize(large);
    screens.until(|screen| is(screen, large, GREEN));
    view.go(Go::Reload);
    screens.until(|screen| is(screen, large, BLUE));

    // Somebody else sees it in the same way.
    let other = house.window();
    let (view, theirs) = other.view(page, large);
    let theirs = Sees::new(theirs);
    theirs.until(|screen| is(screen, large, BLUE));
    drop(view);
    assert!(theirs.is_over());

    window.close_page(page).wait().unwrap();
    browsing.until(|it| it.pages.is_empty());
    let (_view, nothing) = window.view(page, SIZE);
    assert!(Sees::new(nothing).is_over());
}

#[test]
fn what_happens_in_the_browser_is_told_to_all_windows() {
    let house = House::new();
    let (window, other) = (house.window(), house.window());
    let (here, there) = (window.browsing(), other.browsing());
    let session = new_id();
    let page = open(&window, session, &site());
    let (view, screens) = window.view(page, SIZE);
    let screens = Sees::new(screens);
    screens.until(|screen| is(screen, SIZE, BLUE));
    let middle = Point { x: 200.0, y: 150.0 };
    let press = Pointer::Press(Button::Right);
    view.input(Input::Pointer(middle, press, Modifiers::default()));
    let is_menu = |event: &Event| matches!(event, Event::Menu(it, _) if *it == page);
    for browsing in [here, there] {
        Sees::new(browsing).until(|it| it.events.iter().any(is_menu));
    }
}

#[test]
fn a_page_of_an_agent_is_known_as_soon_as_a_window_hears_of_it() {
    let house = House::new();
    let window = house.window();
    let browsing = Sees::new(window.browsing());
    let session = new_id();
    let open = Action::Open {
        address: site(),
        page: None,
    };
    let browser = house.bench.engine.browser();
    browser.act(session, open, |opened| drop(opened.unwrap()));
    let mut opened = None;
    let there = browsing.until(|it| {
        opened = it.events.iter().find_map(|event| match event {
            Event::Opened(owner, page) if *owner == session => Some(*page),
            _ => None,
        });
        opened.is_some()
    });
    let page = opened.unwrap();
    assert_eq!(there.pages[&session][0].id, page);

    // It can be shown now, or in a moment.
    let (view, screens) = window.view(page, SIZE);
    Sees::new(screens).until(|screen| is(screen, SIZE, BLUE));
    let is_under = |it: &Browsing, control: Control| it.pages[&session][0].control == control;
    view.take_control();
    browsing.until(|it| is_under(it, Control::User { asked: None }));
    window.hand_back_page(page).wait().unwrap();
    let back = Event::HandedBack(session, page);
    browsing.until(|it| it.events.contains(&back) && is_under(it, Control::Agent));
}

#[test]
fn a_window_learns_that_the_browser_has_died_with_the_service() {
    let house = House::new();
    let (is_back, back) = mpsc::channel();
    let back = Mutex::new(back);
    let revive = move || {
        let back = back.lock().unwrap().recv_timeout(PATIENCE);
        back.map_err(io::Error::other)
    };
    let window = house.window_with(revive, |_, _| {});
    let browsing = Sees::new(window.browsing());
    open(&window, new_id(), &site());
    browsing.until(|it| !it.pages.is_empty());

    let House {
        bench,
        windows,
        run,
        ..
    } = house;
    drop(windows);
    let bench = bench.restart();
    let (windows, _heard) = admit(run.path());
    windows.show(Ok(bench.engine.clone()));
    is_back.send(()).unwrap();
    let news = browsing.until(|it| it.events.contains(&Event::Died));
    assert!(news.pages.is_empty());
}

#[test]
fn a_window_learns_why_no_page_can_be_opened() {
    let house = House::new();
    let missing = "/no/such/browser";
    let programs = house.bench.engine.browser().programs();
    programs.choose(Some(missing.into()));
    let opened = house.window().open_page(new_id(), None).wait().unwrap();
    let why = NoBrowser::ChosenMissing(missing.into());
    assert_eq!(opened, Err(Refusal::NoBrowser(why)));
}

#[test]
fn a_view_ends_with_the_service() {
    let house = House::new();
    let window = house.window();
    let page = open(&window, new_id(), &site());
    let (_view, screens) = window.view(page, SIZE);
    let screens = Sees::new(screens);
    screens.until(|screen| is(screen, SIZE, BLUE));
    house.windows.goodbye();
    while screens.0.recv().is_ok() {}
}

/// A page at double density that draws all the time, as a window sees it and as the service does.
#[test]
fn a_large_page_moves_in_a_window_about_as_fast_as_in_the_service() {
    let house = House::new();
    let window = house.window();
    let page = open(&window, new_id(), &format!("{}/moving", site()));
    let size = Size {
        width: 1440,
        height: 900,
        scale: 2.0,
    };
    let is_large_and_whole = |screen: Option<Screen>| {
        let picture = screen.expect("it goes on").picture;
        picture.is_some_and(|it| {
            // Each has one color, so one that is overwritten while it is copied has two.
            let (pixels, _) = it.pixels.as_chunks::<4>();
            (it.width, it.height) == (2880, 1800) && pixels.first() == pixels.last()
        })
    };
    let (view, mut screens) = window.view(page, SIZE);
    // The page is not found yet, and learns of it all the same.
    view.resize(size);
    while !is_large_and_whole(screens.next_blocking()) {}

    // Both in the same time, so that whatever else the machine does slows down both.
    let events = house.bench.engine.browser().subscribe();
    let end = Instant::now() + Duration::from_secs(3);
    let counts = thread::spawn(move || {
        let mut drawn = 0;
        while Instant::now() < end {
            drawn += u32::from(events.next_blocking() == Some(Event::Drawn(page)));
        }
        drawn
    });
    let mut there = 0;
    while Instant::now() < end {
        assert!(is_large_and_whole(screens.next_blocking()));
        there += 1;
    }
    let drawn = counts.join().unwrap();
    println!(
        "{} pictures a second in the window, {} drawn",
        there / 3,
        drawn / 3
    );
    assert!(there * 2 > drawn, "{there} of {drawn}");
}
