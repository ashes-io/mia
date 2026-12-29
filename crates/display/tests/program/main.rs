//! The display as a program on it sees it, and what mia sees of the program.
#![cfg(unix)]

mod guest;

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    time::Duration,
};

use mia_display::{Button, Change, Display, MenuKey, Modifiers, Point, Pointer, Size, WindowId};
use wayland_protocols::{
    wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape,
    xdg::shell::client::xdg_toplevel::XdgToplevel,
};

use guest::{Guest, Window};

const WHITE: [u8; 4] = [255; 4];

const SMALL: Size = Size {
    width: 300,
    height: 200,
    scale: 1.0,
};

/// A display, and a program with one window that fills it.
struct Desktop {
    display: Display,
    changes: Receiver<Change>,
    guest: Guest,
    window: Window,
    toplevel: XdgToplevel,
    id: WindowId,
}

impl Desktop {
    fn new() -> Self {
        let (sender, changes) = channel();
        let tell = move |change| drop(sender.send(change));
        let (display, socket) = Display::open(tell).unwrap();
        let mut guest = Guest::new(socket);
        let (window, toplevel) = guest.window("A window");
        guest.hears();
        let Ok(Change::Titled(id)) = changes.try_recv() else {
            panic!("the window tells its title");
        };
        display.resize(id, SMALL);
        guest.hears();
        Self {
            display,
            changes,
            guest,
            window,
            toplevel,
            id,
        }
    }

    /// Fills the window with one colour.
    fn draw(&mut self, width: i32, height: i32) {
        self.guest.draw(&self.window, (width, height), WHITE);
    }

    fn point(&self, x: f64, y: f64, pointer: Pointer) {
        self.display
            .point(self.id, Point { x, y }, pointer, Modifiers::default());
    }

    fn changes(&self) -> Vec<Change> {
        self.changes.try_iter().collect()
    }
}

#[test]
fn a_window_fills_the_screen_and_is_seen() {
    let (sender, changes) = channel();
    let (display, socket) = Display::open(move |change| drop(sender.send(change))).unwrap();
    let mut guest = Guest::new(socket);
    let (window, toplevel) = guest.window("Pages");
    let told = ["be 1280×800 active in full screen", "scale 1"];
    assert_eq!(guest.hears(), told);
    let Change::Titled(id) = changes.recv().unwrap() else {
        panic!("the window tells its title");
    };
    assert!(display.screen(id).unwrap().picture.is_none());

    let size = Size {
        width: 30,
        height: 20,
        scale: 1.5,
    };
    display.resize(id, size);
    assert_eq!(
        guest.hears(),
        ["scale 1.5", "be 30×20 active in full screen"]
    );
    window.shell.set_window_geometry(0, 0, 30, 20);
    guest.draw(&window, (45, 30), [10, 20, 30, 40]);
    guest.hears();
    assert_eq!(changes.try_iter().collect::<Vec<_>>(), [Change::Drawn(id)]);
    let picture = display.screen(id).unwrap().picture.unwrap();
    assert_eq!((picture.width, picture.height), (45, 30));
    // Nothing lies behind a window, so it cannot be seen through.
    assert_eq!(picture.pixels, [10, 20, 30, 255].repeat(45 * 30));

    toplevel.destroy();
    guest.hears();
    assert!(display.screen(id).is_none());
}

#[test]
fn a_window_draws_only_while_someone_looks_at_it() {
    let mut desktop = Desktop::new();
    desktop.draw(300, 200);
    assert_eq!(desktop.guest.hears(), [""; 0]);
    let awake = desktop.display.wake(desktop.id);
    assert_eq!(desktop.guest.hears(), ["picture back", "draw"]);
    desktop.draw(300, 200);
    assert_eq!(desktop.guest.hears(), ["picture back", "draw"]);
    drop(awake);
    desktop.draw(300, 200);
    assert_eq!(desktop.guest.hears(), [""; 0]);
}

#[test]
fn a_window_cannot_leave_the_full_screen() {
    let mut desktop = Desktop::new();
    let (_, toplevel) = desktop.guest.window("Another");
    desktop.guest.hears();
    let titled = desktop.changes();
    let [Change::Titled(another)] = titled[..] else {
        panic!("one window has a title now: {titled:?}");
    };
    toplevel.unset_fullscreen();
    let told = ["be 1280×800 active in full screen"];
    assert_eq!(desktop.guest.hears(), told);
    assert_eq!(desktop.changes(), [Change::WantsLess(another)]);
    toplevel.set_fullscreen(None);
    assert_eq!(desktop.guest.hears(), told);
}

#[test]
fn a_window_that_takes_a_size_of_its_own_is_told_again() {
    let mut desktop = Desktop::new();
    let _awake = desktop.display.wake(desktop.id);
    desktop.window.shell.set_window_geometry(0, 0, 640, 480);
    desktop.draw(640, 480);
    let told = ["picture back", "draw", "be 300×200 active in full screen"];
    assert_eq!(desktop.guest.hears(), told);
    desktop.window.shell.set_window_geometry(0, 0, 300, 200);
    desktop.draw(300, 200);
    assert_eq!(desktop.guest.hears(), ["picture back", "draw"]);
}

#[test]
fn a_popup_lies_inside_the_window_and_gets_the_mouse() {
    let mut desktop = Desktop::new();
    let _awake = desktop.display.wake(desktop.id);
    desktop.draw(300, 200);
    desktop.guest.hears();
    let (popup, role) = desktop.guest.popup(&desktop.window, (250, 10), (100, 40));
    let told = ["popup: be 100×40 at 200,10", "scale 1"];
    assert_eq!(desktop.guest.hears(), told);

    // It has a shadow of ten pixels, and is half transparent.
    popup.shell.set_window_geometry(10, 10, 100, 40);
    desktop.guest.draw(&popup, (120, 60), [50, 100, 0, 128]);
    desktop.guest.hears();
    let screen = desktop.display.screen(desktop.id).unwrap();
    let [shown] = &screen.popups[..] else {
        panic!("one popup is shown");
    };
    assert_eq!(shown.at, Point { x: 190.0, y: 0.0 });
    assert_eq!(shown.picture.pixels[..4], [99, 199, 0, 128]);

    desktop.point(210.0, 15.0, Pointer::Move);
    assert_eq!(desktop.guest.hears(), ["mouse: enter popup at 20,15"]);
    desktop.point(20.0, 15.0, Pointer::Move);
    assert_eq!(
        desktop.guest.hears(),
        ["mouse: leave popup", "mouse: enter window at 20,15"]
    );
    role.destroy();
    desktop.guest.hears();
    let screen = desktop.display.screen(desktop.id).unwrap();
    assert!(screen.popups.is_empty());
}

#[test]
fn the_mouse_presses_and_turns_in_the_window_that_it_points_at() {
    let mut desktop = Desktop::new();
    desktop.draw(300, 200);
    let held = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    let at = Point { x: 5.0, y: 6.5 };
    let press = Pointer::Press(Button::Left);
    desktop.display.point(desktop.id, at, press, held);
    desktop.point(5.0, 6.5, Pointer::Release(Button::Left));
    let wheel = Pointer::Wheel {
        right: 0.0,
        down: 1.5,
    };
    desktop.point(5.0, 6.5, wheel);
    assert_eq!(
        desktop.guest.hears(),
        [
            "keys: enter window",
            "keys: hold 0",
            "keys: hold 4",
            "mouse: enter window at 5,6.5",
            "mouse: 0x110 Pressed",
            "keys: hold 0",
            "mouse: at 5,6.5",
            "mouse: 0x110 Released",
            "mouse: at 5,6.5",
            "mouse: VerticalScroll 180",
        ]
    );
    desktop.guest.show_cursor(Shape::Text);
    desktop.guest.hears();
    let screen = desktop.display.screen(desktop.id).unwrap();
    assert_eq!(screen.cursor, "text");
}

#[test]
fn keys_go_to_the_window_that_the_user_types_in() {
    let mut desktop = Desktop::new();
    desktop.display.press(desktop.id, MenuKey::Down);
    assert_eq!(
        desktop.guest.hears(),
        [
            "keys: enter window",
            "keys: hold 0",
            "keys: 108 Pressed",
            "keys: 108 Released"
        ]
    );
}

#[test]
fn text_goes_from_one_clipboard_to_the_other() {
    let mut desktop = Desktop::new();
    desktop.display.focus(desktop.id);
    desktop.guest.hears();
    desktop.guest.copy("复制 this");
    assert_eq!(desktop.guest.hears(), ["copy: text/plain"]);
    let change = desktop.changes.recv_timeout(Duration::from_secs(30));
    assert_eq!(change, Ok(Change::Copied("复制 this".into())));
    desktop.display.offer("粘贴".into());
    desktop.guest.hears();
    assert_eq!(desktop.guest.paste(), "粘贴");
}

#[test]
fn something_else_can_wait_until_the_program_has_taken_in_what_came_before() {
    let mut desktop = Desktop::new();
    let (sender, done) = channel();
    let later = |what: &'static str| {
        let sender = sender.clone();
        desktop
            .display
            .then(desktop.id, move || sender.send(what).unwrap());
    };
    desktop.point(5.0, 5.0, Pointer::Press(Button::Left));
    later("first");
    desktop.point(5.0, 5.0, Pointer::Release(Button::Left));
    later("second");
    later("third");
    // The program is busy with something of its own.
    let early = done.recv_timeout(Duration::from_millis(50));
    assert_eq!(early, Err(RecvTimeoutError::Timeout));
    let heard = desktop.guest.hears();
    assert_eq!(heard.last().unwrap(), "mouse: 0x110 Released");
    desktop.guest.hears();
    assert_eq!(
        done.try_iter().collect::<Vec<_>>(),
        ["first", "second", "third"]
    );

    // Nothing waits for a window that has gone.
    desktop.toplevel.destroy();
    desktop.guest.hears();
    desktop
        .display
        .then(desktop.id, move || sender.send("last").unwrap());
    assert_eq!(done.recv_timeout(Duration::from_secs(30)), Ok("last"));
}

#[test]
fn the_text_cursor_is_known_while_someone_can_type() {
    let mut desktop = Desktop::new();
    let field = desktop.guest.field();
    desktop.guest.hears();
    desktop.display.focus(desktop.id);
    let heard = desktop.guest.hears();
    assert!(
        heard.contains(&"text: enter window".to_owned()),
        "{heard:?}"
    );

    let caret = |desktop: &Desktop| desktop.display.screen(desktop.id).unwrap().caret;
    let nowhere = || field.set_cursor_rectangle(0, 0, 0, 0);
    field.enable();
    nowhere();
    field.commit();
    // Some programs tell nothing more until this has been answered.
    assert_eq!(desktop.guest.hears(), ["text: done 1"]);
    assert_eq!(caret(&desktop), None);
    field.set_cursor_rectangle(12, 34, 1, 18);
    field.commit();
    assert_eq!(desktop.guest.hears(), ["text: done 2"]);
    let shown = caret(&desktop).expect("someone can type");
    assert_eq!(shown.at, Point { x: 12.0, y: 34.0 });
    assert_eq!((shown.width, shown.height), (1.0, 18.0));
    // The program has said this of another window.
    nowhere();
    field.commit();
    desktop.guest.hears();
    assert_eq!(caret(&desktop), Some(shown));
    field.disable();
    field.commit();
    desktop.guest.hears();
    assert_eq!(caret(&desktop), None);
}
