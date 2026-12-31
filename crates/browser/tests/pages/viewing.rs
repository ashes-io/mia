//! What the user sees of a page and does to it.

use std::{
    fs,
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use mia_browser::{
    Action, Button, Control, Event, Go, Input, Key, Menu, Modifiers, PageId, Point, Pointer,
    Screen, Size, View, WantsFiles,
};
use serde_json::{Value, json};

use crate::common::{Agent, Site, browser, eventually, folder};

const SIZE: Size = Size {
    width: 900,
    height: 600,
    scale: 1.0,
};

/// The user has only two hands: lists close when the user presses in another window.
static HANDS: Mutex<()> = Mutex::new(());

/// A page in front of the user, in a session whose agent helps to look into it.
struct Seen<'a> {
    agent: Agent<'a>,
    page: PageId,
    view: View,
    _hands: MutexGuard<'a, ()>,
}

impl Seen<'_> {
    fn open(path: &str) -> Self {
        let agent = Agent::new(browser());
        let page = agent.open(Site::shared().page(path));
        Self::of(agent, page)
    }

    /// Shows the page, and waits until it is there in the right size.
    fn of(agent: Agent<'static>, page: PageId) -> Self {
        let hands = HANDS.lock().unwrap_or_else(PoisonError::into_inner);
        let view = agent.browser.view(page, SIZE).expect("the page is open");
        let seen = Self {
            agent,
            page,
            view,
            _hands: hands,
        };
        seen.until(|screen| {
            let picture = screen.picture.as_ref()?;
            (picture.width == SIZE.width && picture.height == SIZE.height).then_some(())
        });
        seen
    }

    /// Waits until the screen shows something.
    #[track_caller]
    fn until<T>(&self, wanted: impl Fn(&Screen) -> Option<T>) -> T {
        let look = || wanted(&self.view.screen());
        let drawn = Event::Drawn(self.page);
        look().unwrap_or_else(|| {
            self.agent
                .wait_for(|event| if *event == drawn { look() } else { None })
        })
    }

    /// Looks into the page without disturbing whoever has control.
    fn script(&self, script: &str) -> Value {
        let user = self.agent.pages()[0].control != Control::Agent;
        if user {
            self.agent.browser.hand_back(self.page);
        }
        self.agent.evaluate(self.page, script)
    }

    /// Waits until an expression has this value.
    #[track_caller]
    fn becomes(&self, script: &str, expected: impl Into<Value>) {
        let expected = expected.into();
        eventually(|| (self.script(script) == expected).then_some(()));
    }

    /// The middle of the element that this expression finds.
    fn middle(&self, element: &str) -> Point {
        let script = format!(
            "(box => [box.x + box.width / 2, box.y + box.height / 2])({element}.getBoundingClientRect())"
        );
        let place = self.script(&script);
        Point {
            x: place[0].as_f64().unwrap(),
            y: place[1].as_f64().unwrap(),
        }
    }

    fn press(&self, at: Point) {
        self.press_with(Button::Left, at, Modifiers::default());
    }

    fn press_with(&self, button: Button, at: Point, held: Modifiers) {
        for pointer in [
            Pointer::Move,
            Pointer::Press(button),
            Pointer::Release(button),
        ] {
            self.view.input(Input::Pointer(at, pointer, held));
        }
    }

    fn key(&self, key: &str) {
        let key = Key::parse(key).unwrap();
        self.view.input(Input::KeyDown(key.clone()));
        self.view.input(Input::KeyUp(key));
    }
}

#[test]
fn the_picture_has_the_size_and_density_that_it_is_given() {
    let seen = Seen::open("form");
    seen.view.resize(Size {
        width: 500,
        height: 700,
        scale: 2.0,
    });
    let picture = seen.until(|screen| {
        let picture = screen.picture.clone()?;
        (picture.width == 1000).then_some(picture)
    });
    assert_eq!(
        (picture.height, picture.pixels.len()),
        (1400, 1000 * 1400 * 4)
    );
    seen.becomes(
        "[innerWidth, innerHeight, devicePixelRatio]",
        json!([500, 700, 2]),
    );
    // The page is white, and something is written on it.
    let pixels = picture.pixels.as_chunks::<4>().0;
    assert_eq!(pixels[0], [255; 4]);
    assert!(
        pixels.iter().any(|pixel| pixel[..3] == [0xd6, 0x57, 0x24]),
        "the button is blue"
    );

    // An agent still hits what it means.
    seen.agent.click(seen.page, "checkbox \"Gift wrap").unwrap();
    assert_eq!(
        seen.script("document.querySelector('[name=gift]').checked"),
        true
    );
}

#[test]
fn a_page_that_nobody_looks_at_stands_still() {
    let agent = Agent::new(browser());
    let page = agent.open(Site::shared().page("moving"));
    let frames = || agent.evaluate(page, "frames").as_u64().unwrap();
    // Asking makes it move a little.
    let before = frames();
    thread::sleep(Duration::from_millis(1_000));
    let asked = frames() - before;
    assert!(asked < 30, "{asked} frames in a second");

    let seen = Seen::of(agent, page);
    seen.becomes(&format!("frames > {before} + 60"), true);
}

#[test]
fn text_is_typed_and_composed_where_the_user_presses() {
    let seen = Seen::open("chinese");
    assert_eq!(seen.view.screen().caret, None);
    let field = seen.middle("line");
    seen.press(field);
    let caret = seen.until(|screen| screen.caret);
    assert!(
        (caret.at.y - field.y).abs() < 30.0,
        "{caret:?} is at {field:?}"
    );
    let control = Control::User { asked: None };
    assert_eq!(
        seen.agent.pages()[0].control,
        control,
        "pressing takes over"
    );

    seen.key("a");
    for (text, cursor) in [("ni", 2), ("ni hao", 6), ("你好", 2)] {
        seen.view.input(Input::Compose {
            text: text.into(),
            cursor,
        });
    }
    seen.view.input(Input::Text("你好".into()));
    seen.key("Backspace");
    seen.becomes("line.value", "a你");
    seen.until(|screen| screen.caret.filter(|now| now.at.x > caret.at.x + 10.0));
    let events = seen.script("window.seen.join(' ')");
    let events = events.as_str().unwrap();
    assert!(
        events.contains("compositionstart") && events.contains("compositionend:你好"),
        "{events}"
    );
}

#[test]
fn a_selection_list_opens_over_the_page() {
    let seen = Seen::open("form");
    let city = seen.middle("document.querySelector('[name=city]')");
    seen.press(city);
    let popup = seen.until(|screen| screen.popups.first().cloned());
    assert!(popup.at.y > city.y - 200.0 && popup.picture.height > 50);
    for key in ["ArrowDown", "ArrowDown", "Enter"] {
        seen.key(key);
    }
    seen.until(|screen| screen.popups.is_empty().then_some(()));
    seen.becomes("document.querySelector('[name=city]').value", "sh");

    seen.press(city);
    let popup = seen.until(|screen| screen.popups.first().cloned());
    let first = Point {
        x: city.x,
        y: popup.at.y + 24.0,
    };
    seen.press(first);
    seen.until(|screen| screen.popups.is_empty().then_some(()));
    let value = seen.script("document.querySelector('[name=city]').value");
    assert_ne!(value, "sh");
}

#[test]
fn the_cursor_says_what_lies_under_it() {
    let seen = Seen::open("form");
    for (element, cursor) in [
        ("document.querySelector('[name=name]')", "text"),
        ("document.body", "default"),
    ] {
        let at = seen.middle(element);
        seen.view
            .input(Input::Pointer(at, Pointer::Move, Modifiers::default()));
        seen.until(|screen| (screen.cursor == cursor).then_some(()));
    }
}

#[test]
fn the_wheel_scrolls_without_taking_control() {
    let seen = Seen::open("long");
    let at = Point { x: 400.0, y: 300.0 };
    eventually(|| {
        seen.view
            .input(Input::Pointer(at, Pointer::Move, Modifiers::default()));
        let wheel = Pointer::Wheel {
            right: 0.0,
            down: 1.0,
        };
        seen.view
            .input(Input::Pointer(at, wheel, Modifiers::default()));
        (seen.agent.evaluate(seen.page, "scrollY").as_f64() > Some(50.0)).then_some(())
    });
    assert_eq!(seen.agent.pages()[0].control, Control::Agent);
}

#[test]
fn text_is_copied_out_and_pasted_in() {
    let seen = Seen::open("chinese");
    seen.script("area.focus(); 0");
    seen.view.offer("初".into());
    seen.key("Control+v");
    seen.becomes("area.value", "初");

    seen.press(seen.middle("line"));
    seen.until(|screen| screen.caret);
    seen.view.input(Input::Text("复制 this".into()));
    seen.key("Control+a");
    seen.key("Control+c");
    let copied = Event::Copied("复制 this".into());
    seen.agent
        .wait_for(|event| (*event == copied).then_some(()));
    seen.view.offer("粘贴".into());
    seen.key("End");
    seen.key("Control+v");
    seen.becomes("line.value", "复制 this粘贴");
}

#[test]
fn the_user_goes_through_the_web_as_in_any_browser() {
    let agent = Agent::new(browser());
    let (sender, opened) = std::sync::mpsc::channel();
    let address = Site::shared().page("form");
    browser().open(
        agent.session,
        address.strip_prefix("http://"),
        move |page| {
            sender.send(page).unwrap();
        },
    );
    let page = opened.recv().unwrap().unwrap();
    assert_eq!(agent.pages()[0].control, Control::User { asked: None });
    let seen = Seen::of(agent, page);
    let arrives = |title: &str, back: bool, forward: bool| {
        eventually(|| {
            let page = &seen.agent.pages()[0];
            let arrived = page.title == title && !page.loading;
            let there = (page.can_go_back, page.can_go_forward) == (back, forward);
            (arrived && there).then_some(())
        });
    };
    arrives("Order form", false, false);
    seen.view.go(Go::To(Site::shared().page("long")));
    arrives("Long page", true, false);
    seen.view.go(Go::Back);
    arrives("Order form", false, true);
    seen.view.go(Go::Forward);
    arrives("Long page", true, false);
    seen.script("document.title = 'Changed'; 0");
    arrives("Changed", true, false);
    seen.view.go(Go::Reload);
    arrives("Long page", true, false);
    browser().close(page);
    eventually(|| seen.agent.pages().is_empty().then_some(()));
}

#[test]
fn a_page_looks_as_before_while_it_shows_a_dialog() {
    let seen = Seen::open("form");
    let before = eventually(|| {
        let now = seen.view.screen().picture?;
        thread::sleep(Duration::from_millis(300));
        (seen.view.screen().picture.as_ref() == Some(&now)).then_some(now)
    });
    seen.script("setTimeout(() => { alert('Stop'); document.body.prepend('Gone on') }); 0");
    eventually(|| seen.agent.pages()[0].dialog.clone());
    // The browser takes a moment to draw its own dialog.
    thread::sleep(Duration::from_secs(1));
    let screen = seen.view.screen();
    assert!(screen.picture.as_ref() == Some(&before) && screen.popups.is_empty());

    seen.view.answer(true, None);
    seen.until(|screen| (screen.picture.as_ref() != Some(&before)).then_some(()));
}

#[test]
fn the_user_answers_dialogs_and_gives_files() {
    let seen = Seen::open("dialog");
    seen.press(seen.middle("document.querySelectorAll('button')[1]"));
    eventually(|| seen.agent.pages()[0].dialog.clone());
    seen.view.answer(true, None);
    eventually(|| seen.agent.pages()[0].dialog.is_none().then_some(()));
    seen.becomes("out.textContent", "confirm true");

    drop(seen);
    let seen = Seen::open("files");
    let field = seen.middle("document.querySelector('[type=file]')");
    seen.press(field);
    let wanted = eventually(|| seen.agent.pages()[0].wants_files);
    assert_eq!(wanted, WantsFiles::Many);
    let file = folder().join("any where.txt");
    fs::write(&file, "x").unwrap();
    seen.view.give_files(&[file]);
    seen.becomes(
        "document.querySelector('[type=file]').files[0]?.name",
        "any where.txt",
    );
    assert_eq!(seen.agent.pages()[0].wants_files, None);
}

#[test]
fn a_view_keeps_showing_its_page_while_the_agent_acts_on_one_behind() {
    let seen = Seen::open("tabs");
    let answer = seen
        .agent
        .click(seen.page, "link \"Open the form beside this")
        .unwrap();
    let form = crate::common::id(&answer["opened"][0]);
    seen.agent.click(form, "checkbox \"Gift wrap").unwrap();
    seen.agent.shoot(form, None);
    // It is back in front, so it reacts.
    eventually(|| {
        seen.press(seen.middle("document.querySelectorAll('button')[1]"));
        (seen.script("Number(count.textContent)").as_u64() > Some(0)).then_some(())
    });
}

#[test]
fn of_two_viewed_pages_in_one_window_the_one_that_was_pressed_last_draws() {
    let seen = Seen::open("tabs");
    let answer = seen
        .agent
        .click(seen.page, "link \"Open the form beside this")
        .unwrap();
    let form = crate::common::id(&answer["opened"][0]);
    let beside = seen.agent.browser.view(form, SIZE).unwrap();
    let still = seen.view.screen().picture;
    let changes = || seen.script("void document.body.prepend('One more line. ')");
    changes();
    thread::sleep(Duration::from_millis(500));
    assert!(
        seen.view.screen().picture == still,
        "the other one is shown"
    );

    let corner = Point { x: 2.0, y: 2.0 };
    seen.press(corner);
    let differs = |screen: &Screen| (screen.picture != still).then_some(());
    seen.until(differs);

    let press = Pointer::Press(Button::Left);
    beside.input(Input::Pointer(corner, press, Modifiers::default()));
    drop(beside);
    let still = seen.view.screen().picture;
    changes();
    seen.until(|screen| (screen.picture != still).then_some(()));
}

#[test]
fn a_view_does_not_flicker_while_the_agent_takes_pictures() {
    let seen = Seen::open("form");
    let button = seen.agent.find(seen.page, "button \"Send");
    seen.view.resize(Size { scale: 2.0, ..SIZE });
    seen.becomes("devicePixelRatio", 2);
    // The browser may draw the page more than once until it is sharp.
    let at_rest = eventually(|| {
        let picture = || seen.view.screen().picture;
        let now = picture().filter(|picture| picture.width == 1800)?;
        thread::sleep(Duration::from_millis(300));
        (picture().as_ref() == Some(&now)).then_some(now)
    });
    let action = |element| Action::Screenshot {
        page: seen.page,
        element,
    };
    for element in [None, Some(button)] {
        let answer = seen.agent.start(action(element));
        while answer.try_recv().is_err() {
            let now = seen.view.screen().picture.unwrap();
            assert!(now == at_rest, "the view shows {now:?} meanwhile");
        }
    }
    assert_eq!(seen.agent.shoot(seen.page, None), (900, 600));
    let (width, height) = seen.agent.shoot(seen.page, Some(button));
    assert!(width < 200 && height < 60, "{width}×{height}");
}

#[test]
fn a_menu_is_left_to_the_page_or_to_mia() {
    let seen = Seen::open("fields");
    let ask = |element: &str| {
        seen.press_with(Button::Right, seen.middle(element), Modifiers::default());
    };
    let told = |menu: Menu| {
        let event = Event::Menu(seen.page, menu);
        seen.agent.wait_for(|told| (*told == event).then_some(()));
    };
    seen.script(
        "document.body.insertAdjacentHTML('afterbegin', '<a id=way href=/form>A link</a>')",
    );
    ask("way");
    told(Menu {
        link: Some(Site::shared().page("form")),
        can_copy: false,
        can_paste: false,
    });
    ask("document.querySelector('textarea')");
    told(Menu {
        link: None,
        can_copy: false,
        can_paste: true,
    });
    seen.script(
        "document.oncontextmenu = () => { document.title = 'Its own menu'; return false }; 0",
    );
    ask("way");
    eventually(|| (seen.agent.pages()[0].title == "Its own menu").then_some(()));
    assert!(seen.view.screen().popups.is_empty());
}

#[test]
fn escape_ends_the_full_screen_of_a_page() {
    let seen = Seen::open("fields");
    seen.script("document.onclick = () => document.body.requestFullscreen(); 0");
    seen.press(Point { x: 5.0, y: 5.0 });
    seen.becomes("document.fullscreenElement !== null", true);
    seen.key("Escape");
    seen.becomes("document.fullscreenElement !== null", false);
    seen.becomes(
        "[innerWidth, innerHeight]",
        json!([SIZE.width, SIZE.height]),
    );
}

#[test]
fn keys_that_are_held_change_what_a_press_does() {
    let seen = Seen::open("tabs");
    let count = "document.querySelectorAll('button')[1]";
    seen.script(&format!(
        "{count}.onclick = event => {{ count.textContent = [event.ctrlKey, event.shiftKey] }}; 0"
    ));
    let held = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let at = seen.middle(count);
    seen.press_with(Button::Left, at, held);
    seen.becomes("count.textContent", "false,true");
    seen.press(at);
    seen.becomes("count.textContent", "false,false");

    // A page opened like this stays behind the one that the user views.
    let held = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    seen.press_with(Button::Left, seen.middle("document.links[0]"), held);
    let behind = eventually(|| seen.agent.pages().get(1).cloned());
    assert_eq!(behind.opener, Some(seen.page));
    seen.script("count.textContent = ''");
    eventually(|| {
        seen.press(at);
        (seen.script("count.textContent") == "false,false").then_some(())
    });
}
