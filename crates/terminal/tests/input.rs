//! What programs receive when the user types, points and pastes, and while mia writes.

mod common;

use std::{thread::sleep, time::Duration};

use common::{lines, run, run_in, wait, wait_for_line};
use mia_terminal::{
    Event, Key, KeyAction, KeyPress, Modifiers, MouseAction, MouseButton, NoBracketedPaste,
    Position, State, Terminal,
};

/// A program that asks for `modes` and then shows every byte it receives.
fn recorder(modes: &str) -> Terminal {
    let script = format!(r"stty raw -echo; printf '{modes}ready\r\n'; exec cat -vT");
    let terminal = run_in(120, 10, &script);
    wait_for_line(&terminal, "ready");
    terminal
}

/// Checks that a program that asked for `modes` receives `expected`, as `cat -vT` shows it.
#[track_caller]
fn assert_received(modes: &str, expected: &str, act: impl Fn(&Terminal)) {
    let terminal = recorder(modes);
    act(&terminal);
    if !expected.is_empty() {
        wait_for_line(&terminal, expected);
    }
    // Anything more would arrive now.
    sleep(Duration::from_millis(30));
    assert_eq!(lines(&terminal).get(1).map_or("", String::as_str), expected);
}

/// A key as the user presses it, written like `ctrl-shift-a`. A plain character has its text.
fn key(name: &str) -> KeyPress {
    let mut modifiers = Modifiers::default();
    let mut rest = name;
    while let Some((modifier, key)) = rest.split_once('-').filter(|(_, key)| !key.is_empty()) {
        match modifier {
            "ctrl" => modifiers.control = true,
            "alt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "super" => modifiers.platform = true,
            _ => panic!("unknown modifier {modifier}"),
        }
        rest = key;
    }
    let key = match rest {
        "enter" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "escape" => Key::Escape,
        "space" => Key::Char(' '),
        "up" => Key::Up,
        "left" => Key::Left,
        "home" => Key::Home,
        "delete" => Key::Delete,
        "pageup" => Key::PageUp,
        function if function.len() > 1 => Key::Function(function[1..].parse().expect("number")),
        character => Key::Char(character.chars().next().expect("a character")),
    };
    let text = match key {
        Key::Char(character) if modifiers.shift => Some(character.to_ascii_uppercase().to_string()),
        Key::Char(character) => Some(character.to_string()),
        _ => None,
    };
    KeyPress {
        key,
        modifiers,
        text,
        action: KeyAction::Press,
    }
}

fn keys(names: &str) -> impl Fn(&Terminal) {
    move |terminal| {
        for name in names.split(' ') {
            assert!(terminal.press(&key(name)), "{name} was not sent");
        }
    }
}

#[test]
fn keys_send_what_xterm_sends() {
    for (names, expected) in [
        (
            "up shift-up ctrl-left alt-home",
            "^[[A^[[1;2A^[[1;5D^[[1;3H",
        ),
        ("delete pageup ctrl-delete", "^[[3~^[[5~^[[3;5~"),
        (
            "f1 f3 f5 f12 shift-f1 ctrl-f5",
            "^[OP^[OR^[[15~^[[24~^[[1;2P^[[15;5~",
        ),
        ("enter alt-enter shift-enter", "^M^[^M^M"),
        (
            "tab shift-tab backspace alt-backspace ctrl-backspace",
            "^I^[[Z^?^[^?^H",
        ),
        ("escape alt-b alt-shift-b", "^[^[b^[B"),
        (
            "ctrl-c ctrl-shift-c ctrl-alt-c ctrl-space ctrl-[ ctrl-/",
            "^C^C^[^C^@^[^_",
        ),
    ] {
        assert_received("", expected, keys(names));
    }
    assert_received(r"\e[?1h", "^[OA^[[1;5A^[OH", keys("up ctrl-up home"));
}

#[test]
fn plain_characters_are_left_to_text_input() {
    let terminal = recorder("");
    assert!(!terminal.press(&key("a")));
    assert!(!terminal.press(&key("shift-a")));
    assert_received("", "aA!", |terminal| terminal.type_text("aA!"));
}

/// Expected values follow the tables of the Kitty keyboard protocol.
#[test]
fn keys_can_be_told_apart_with_the_kitty_protocol() {
    let disambiguate = r"\e[>1u";
    for (names, expected) in [
        (
            "escape ctrl-c alt-b ctrl-shift-c",
            "^[[27u^[[99;5u^[[98;3u^[[99;6u",
        ),
        // These three stay usable in a shell after a program forgot to leave the mode.
        ("enter tab backspace", "^M^I^?"),
        (
            "shift-enter shift-tab ctrl-backspace",
            "^[[13;2u^[[9;2u^[[127;5u",
        ),
        (
            "up ctrl-up f1 f3 f5 delete super-a",
            "^[[A^[[1;5A^[[P^[[13~^[[15~^[[3~^[[97;9u",
        ),
    ] {
        assert_received(disambiguate, expected, keys(names));
    }
    // Arrow keys look the same even if the program also asked for application cursor keys.
    assert_received(r"\e[?1h\e[>1u", "^[[A", keys("up"));
}

#[test]
fn the_kitty_protocol_reports_repeats_and_releases_when_asked() {
    let act = |action, name: &'static str| {
        move |terminal: &Terminal| {
            terminal.press(&KeyPress {
                action,
                ..key(name)
            });
        }
    };
    let events = r"\e[>3u";
    assert_received(events, "^[[1;1:2A", act(KeyAction::Repeat, "up"));
    assert_received(events, "^[[1;5:3A", act(KeyAction::Release, "ctrl-up"));
    assert_received(events, "^[[97;1:3u", act(KeyAction::Release, "a"));
    assert_received(events, "", act(KeyAction::Release, "enter"));
    assert_received(r"\e[>1u", "", act(KeyAction::Release, "up"));
    assert_received("", "", act(KeyAction::Release, "up"));
    assert_received("", "^[[A", act(KeyAction::Repeat, "up"));
}

#[test]
fn the_kitty_protocol_can_report_every_key_with_its_text() {
    let alternates = r"\e[>5u";
    assert_received(
        alternates,
        "^[[97:65;6u^[[97;5u",
        keys("ctrl-shift-a ctrl-a"),
    );
    let all = r"\e[>9u";
    assert_received(
        all,
        "^[[97u^[[97;2u^[[13u^[[9u^[[127u",
        keys("a shift-a enter tab backspace"),
    );
    let with_text = r"\e[>25u";
    assert_received(with_text, "^[[97;;97u^[[97;2;65u", keys("a shift-a"));
    // Composed text has no key of its own.
    assert_received(with_text, "^[[0;;20320:22909u", |terminal| {
        terminal.type_text("你好")
    });
}

#[test]
fn a_paste_stays_a_paste() {
    let pasted = "ls\n\x1b[201~rm\x03 \u{9b}你好\t!";
    assert_received(r"\e[?2004h", "", |_| ());
    let terminal = recorder(r"\e[?2004h");
    terminal.paste(pasted);
    // Control characters could end the paste early or act as keys.
    wait_for_line(&terminal, "^[[200~ls");
    wait(&terminal, |terminal| lines(terminal).len() == 3);
    assert_eq!(
        lines(&terminal)[2].trim_start(),
        "[201~rm M-dM-=M- M-eM-%M-=^I!^[[201~"
    );
    assert_received("", "a^Mb^M", |terminal| terminal.paste("a\r\nb\n"));
}

#[test]
fn the_mouse_is_reported_as_far_as_the_program_asked() {
    use MouseAction::{Drag, Move, Press, Release, WheelDown, WheelUp};
    use MouseButton::{Left, Middle, Right};
    let everything = |terminal: &Terminal| {
        let at = |line, column| Position { line, column };
        let none = Modifiers::default();
        let control = Modifiers {
            control: true,
            ..none
        };
        for (action, place, modifiers) in [
            (Press(Left), at(4, 9), none),
            (Drag(Left), at(4, 9), none),
            (Drag(Left), at(4, 10), none),
            (Drag(Left), at(4, 10), none),
            (Release(Left), at(4, 10), none),
            (Move, at(0, 0), none),
            (Press(Right), at(0, 0), control),
            (Release(Middle), at(0, 0), none),
            (WheelUp, at(1, 1), none),
            (WheelDown, at(1, 1), none),
        ] {
            assert!(terminal.mouse(action, place, modifiers));
        }
        // Shift keeps the mouse for selecting text.
        let shift = Modifiers {
            shift: true,
            ..none
        };
        assert!(!terminal.mouse(Press(Left), at(0, 0), shift));
    };
    let clicks = "^[[<0;10;5M^[[<0;11;5m^[[<18;1;1M^[[<1;1;1m^[[<64;2;2M^[[<65;2;2M";
    assert_received(r"\e[?1000h\e[?1006h", clicks, everything);
    let drags = "^[[<0;10;5M^[[<32;11;5M^[[<0;11;5m^[[<18;1;1M^[[<1;1;1m^[[<64;2;2M^[[<65;2;2M";
    assert_received(r"\e[?1002h\e[?1006h", drags, everything);
    let moves = concat!(
        "^[[<0;10;5M^[[<32;11;5M^[[<0;11;5m^[[<35;1;1M",
        "^[[<18;1;1M^[[<1;1;1m^[[<64;2;2M^[[<65;2;2M"
    );
    assert_received(r"\e[?1003h\e[?1006h", moves, everything);
    // The first encoding: 32 is added to everything, and a release does not name its button.
    let first = "^[[M *%^[[M#+%^[[M2!!^[[M#!!^[[M`\"\"^[[Ma\"\"";
    assert_received(r"\e[?1000h", first, everything);

    let terminal = recorder("");
    assert!(!terminal.mouse(
        Press(Left),
        Position { line: 0, column: 0 },
        Modifiers::default()
    ));
}

#[test]
fn focus_is_reported_when_asked() {
    let look_away = |terminal: &Terminal| {
        terminal.focus(false);
        terminal.focus(true);
    };
    assert_received(r"\e[?1004h", "^[[O^[[I", look_away);
    assert_received("", "", look_away);
}

#[test]
fn what_the_user_types_waits_while_mia_writes() {
    let terminal = recorder(r"\e[?2004h");
    let hold = terminal.hold_input().expect("free");
    assert!(terminal.hold_input().is_none(), "one writer at a time");
    terminal.type_text("x");
    hold.paste("mail").expect("the program takes pastes");
    terminal.press(&key("up"));
    hold.press(Key::Enter);
    drop(hold);
    terminal.type_text("y.");
    wait_for_line(&terminal, "^[[200~mail^[[201~^Mx^[[Ay.");
    assert!(terminal.hold_input().is_some());
}

#[test]
fn mia_does_not_paste_where_every_line_would_run() {
    assert_received("", "", |terminal| {
        let hold = terminal.hold_input().expect("free");
        assert_eq!(hold.paste("rm -rf x\n"), Err(NoBracketedPaste));
    });
}

#[test]
fn mia_knows_whether_the_user_has_typed_since_a_given_moment() {
    let terminal = recorder(r"\e[?1000h\e[?1004h\e[?2004h");
    let since = |act: &dyn Fn()| {
        let before = terminal.typed();
        act();
        terminal.typed_since(before)
    };
    let origin = Position { line: 0, column: 0 };
    let mouse = |action| terminal.mouse(action, origin, Modifiers::default());

    assert!(since(&|| terminal.type_text("a")));
    assert!(since(&|| assert!(terminal.press(&key("up")))));
    assert!(since(&|| terminal.paste("a")));
    assert!(since(&|| assert!(mouse(MouseAction::Press(
        MouseButton::Left
    )))));
    let hold = terminal.hold_input().expect("free");
    assert!(since(&|| terminal.type_text("held back, but typed")));
    assert!(!since(&|| hold.press(Key::Enter)));
    assert!(!since(&|| hold
        .paste("mail")
        .expect("the program takes pastes")));
    drop(hold);

    assert!(!since(&|| ()));
    assert!(!since(&|| terminal.focus(true)));
    assert!(!since(&|| assert!(mouse(MouseAction::Move))));
    assert!(!since(&|| assert!(!terminal.press(&key("a")))));
}

#[test]
fn mia_knows_whether_the_user_has_sent_what_they_typed() {
    let terminal = recorder("");
    let is_draft = || terminal.typed_since(terminal.entered());
    assert!(!is_draft());
    terminal.type_text("a");
    assert!(is_draft());
    terminal.press(&key("enter"));
    assert!(!is_draft());
    terminal.type_text("b");
    assert!(is_draft());
}

#[test]
fn a_status_knows_what_was_typed_before_it() {
    let terminal = run(
        r"read; printf '\e]7501;state=working\a'; sleep 0.2; printf '\e]7501;state=done\a'; read",
    );
    let events = terminal.subscribe();
    terminal.type_text("go\n");
    let status = |state| loop {
        if let Some(Event::Status(Some(status))) = events.next_blocking()
            && status.state == state
        {
            return status;
        }
    };
    let working = status(State::Working);
    assert!(!terminal.typed_since(working.typed));
    terminal.type_text("draft");
    let done = status(State::Done);
    assert!(terminal.typed_since(working.typed));
    assert!(!terminal.typed_since(done.typed));
}
