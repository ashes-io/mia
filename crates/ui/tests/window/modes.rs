//! A session in the agent's own interface, and the change from one mode to the other.

use std::{sync::Arc, thread, time::Duration};

use gpui_kit::{MouseButton, Role, TestAppContext, test::TestQueryExt as _};
use mia_domain::*;
use mia_terminal::Terminal;

use crate::{
    conversation::{SESSION, idle, looking_at},
    sample::{self, Talk, id},
    user::User,
};

/// Someone who looks at an agent's own interface.
pub async fn in_terminal<'a>(
    state: SessionState,
    terminal: Option<Arc<Terminal>>,
    cx: &'a mut TestAppContext,
) -> User<'a> {
    // Programs answer from threads of their own.
    cx.executor().allow_parking();
    let talk = Talk {
        terminal,
        ..Talk::default()
    };
    let mut user = looking_at(state, talk, cx).await;
    user.turn(|session| session.mode = Mode::Terminal);
    user
}

impl User<'_> {
    /// Presses into the agent's own interface.
    pub fn click_terminal(&mut self) {
        let place = self.see(|window| {
            let terminals = window.find_all_by_role(Role::Terminal);
            assert_eq!(terminals.len(), 1);
            terminals[0].bounds().center()
        });
        self.click_at(MouseButton::Left, place);
    }
}

/// Whether this stands on the screen of a terminal.
pub fn shows(terminal: &Terminal, text: &str) -> bool {
    let cells = terminal.screen().cells;
    // Spaces are no cells.
    let shown: String = cells.iter().map(|cell| cell.character).collect();
    shown.contains(&text.replace(' ', ""))
}

#[gpui_kit::test]
async fn what_is_typed_goes_to_the_agents_own_interface(cx: &mut TestAppContext) {
    let terminal = sample::interface("printf 'Agent> '");
    let mut user = in_terminal(idle(), Some(terminal.clone()), cx).await;
    assert!(!user.sees("Message"));
    user.click_terminal();
    user.type_in("fix it");
    user.wait(|_| shows(&terminal, "fix it"));
}

#[gpui_kit::test]
async fn the_letters_and_keys_of_a_terminal_are_to_the_users_liking(cx: &mut TestAppContext) {
    let terminal = sample::interface("printf 'Agent> '");
    let mut user = in_terminal(idle(), Some(terminal.clone()), cx).await;
    // All keys are in sight.
    user.resize(1400., 1600.);
    user.click_terminal();
    user.press("ctrl-k");
    assert!(
        !user.sees("Waits for you, Go to"),
        "the program has the key"
    );
    let columns = terminal.screen().columns;

    user.press("ctrl-shift-k");
    user.type_in("size of letters");
    user.press("enter");
    user.fill("Size of letters in a terminal", "26");
    user.click("Keys");
    user.click("Go to Mia");
    user.press("ctrl-k");
    user.type_in("new parser");
    user.press("enter");
    user.click_terminal();
    // The width of a letter is a whole number of pixels, so it is not exactly the half.
    let fewer = terminal.screen().columns;
    assert!(fewer < columns * 2 / 3, "{fewer} of {columns}");
    user.press("ctrl-k");
    assert!(user.sees("Waits for you, Go to"));
}

#[gpui_kit::test]
async fn the_line_below_a_terminal_comes_to_rest_at_every_width(cx: &mut TestAppContext) {
    let mut user = in_terminal(idle(), None, cx).await;
    for width in (900..1500).step_by(40) {
        // This does not end as long as something is drawn again and again.
        user.resize(width as f32, 900.);
        assert!(user.sees("shop-web"), "{width}");
    }
}

#[gpui_kit::test]
async fn a_program_that_was_started_again_is_shown(cx: &mut TestAppContext) {
    let first = sample::interface("printf First");
    let mut user = in_terminal(idle(), Some(first), cx).await;
    let second = sample::interface("printf Second");
    let backstage = user.backstage.clone();
    let shown = second.clone();
    user.click_terminal();
    (user.cx).update(|cx| backstage.show_terminal(id(SESSION), Some(shown), cx));
    user.type_in("fix it");
    user.wait(|_| shows(&second, "fix it"));
}

#[gpui_kit::test]
async fn whoever_chooses_a_session_types_to_its_agent_whenever_that_comes(cx: &mut TestAppContext) {
    // The session is on stage already, or not. The agent's own interface is there before the user
    // opens the search, or after one of the steps that follow.
    let mut deaf = Vec::new();
    for case in 0..8 {
        let (is_on_stage, arrives) = (case < 4, case % 4);
        let terminal = sample::interface("printf 'Agent> '");
        let mut user = in_terminal(SessionState::Working, None, cx).await;
        if !is_on_stage {
            user.press("ctrl-shift-w");
        }
        let steps: [fn(&mut User); 4] = [
            |_| {},
            |user| user.press("ctrl-shift-k"),
            |user| {
                user.type_in("new parser");
                user.press("enter");
            },
            |user| user.pause(),
        ];
        for (step, act) in steps.into_iter().enumerate() {
            act(&mut user);
            if step == arrives {
                let (backstage, shown) = (user.backstage.clone(), Some(terminal.clone()));
                (user.cx).update(|cx| backstage.show_terminal(id(SESSION), shown, cx));
            }
        }
        user.type_in("fix it");
        let hears = (0..500).any(|_| {
            thread::sleep(Duration::from_millis(10));
            shows(&terminal, "fix it")
        });
        if !hears {
            deaf.push((is_on_stage, arrives));
        }
    }
    assert_eq!(deaf, []);
}

#[gpui_kit::test]
async fn an_agent_that_has_ended_can_be_started_from_its_place(cx: &mut TestAppContext) {
    let ended = SessionState::Stopped { interrupted: false };
    let mut user = in_terminal(ended, None, cx).await;
    assert!(user.sees("The agent is not running"));
    user.click("Start it");
    assert_eq!(user.asked(), [SessionCommand::Resume(id(SESSION)).into()]);
}

#[gpui_kit::test]
async fn the_user_goes_on_typing_after_a_change_of_mode(cx: &mut TestAppContext) {
    let terminal = sample::interface("printf 'Agent> '");
    let mut user = in_terminal(idle(), Some(terminal.clone()), cx).await;
    user.type_in("fix it");
    user.wait(|_| shows(&terminal, "fix it"));
    user.turn(|session| session.mode = Mode::Chat);
    user.type_in("And commit it");
    user.press("enter");
    let say = SessionCommand::Say {
        session: id(SESSION),
        words: "And commit it".into(),
        steer: false,
    };
    assert_eq!(user.asked(), [say.into()]);
}

#[gpui_kit::test]
async fn a_mode_that_is_not_possible_now_says_why(cx: &mut TestAppContext) {
    let mut user = looking_at(SessionState::Working, Talk::default(), cx).await;
    user.backstage.refuses.replace(Some(Refused::AtWork));
    user.click("Terminal");
    assert!(user.sees("That was not done: the agent is at work, and has to end its turn first"));
    let switch = SessionCommand::SwitchMode {
        session: id(SESSION),
        mode: Mode::Terminal,
    };
    assert_eq!(user.asked(), [switch.into()]);
}

#[gpui_kit::test]
async fn the_palette_changes_the_mode(cx: &mut TestAppContext) {
    let mut user = looking_at(idle(), Talk::default(), cx).await;
    user.press("ctrl-k");
    user.type_in("terminal");
    user.press("enter");
    let switch = SessionCommand::SwitchMode {
        session: id(SESSION),
        mode: Mode::Terminal,
    };
    assert_eq!(user.asked(), [switch.into()]);
}

#[gpui_kit::test]
async fn what_is_typed_while_the_interface_is_on_its_way_reaches_it_from_the_first_letter(
    cx: &mut TestAppContext,
) {
    for via_search in [false, true] {
        let terminal = sample::interface("printf 'Agent> '");
        let mut user = in_terminal(SessionState::Working, None, cx).await;
        if via_search {
            user.press("ctrl-shift-w");
            user.press("ctrl-shift-k");
            user.type_in("new parser");
            user.press("enter");
        }
        // Typed before the terminal arrives over the link, including an edited mistake.
        user.type_in("Do x");
        user.press("backspace");

        let (backstage, shown) = (user.backstage.clone(), Some(terminal.clone()));
        (user.cx).update(|cx| backstage.show_terminal(id(SESSION), shown, cx));

        user.type_in("the tests pass");
        let hears_all = (0..300).any(|_| {
            thread::sleep(Duration::from_millis(10));
            shows(&terminal, "Do the tests pass")
        });
        assert!(
            hears_all,
            "via_search={via_search}: early letters were lost"
        );
    }

    // Keys also wait as keys, not bytes, so a program that turns on Kitty keyboard protocol gets
    // the escape sequence it asked for.
    let kitty = sample::interface(r"stty raw -echo; printf '\e[>3uready\r\n'; exec cat -vT");
    user_waits_for_ready(&kitty);
    let mut user = in_terminal(SessionState::Working, None, cx).await;
    user.press("shift-enter");
    let (backstage, shown) = (user.backstage.clone(), Some(kitty.clone()));
    (user.cx).update(|cx| backstage.show_terminal(id(SESSION), shown, cx));
    user.wait(|_| shows(&kitty, "^[[13;2u"));
}

#[gpui_kit::test]
async fn keys_typed_before_opening_search_or_leaving_do_not_spill_into_the_terminal(
    cx: &mut TestAppContext,
) {
    let terminal = sample::interface("printf 'Agent> '");
    let mut user = in_terminal(SessionState::Working, None, cx).await;
    user.type_in("Do ");

    // Global shortcuts still work at once while waiting, and opening Search drops buffered keys.
    user.press("ctrl-shift-k");
    assert!(user.sees("Waits for you, Go to"));
    user.type_in("elsewhere");

    let (backstage, shown) = (user.backstage.clone(), Some(terminal.clone()));
    (user.cx).update(|cx| backstage.show_terminal(id(SESSION), shown, cx));
    user.press("escape");
    user.pause();
    thread::sleep(Duration::from_millis(150));
    assert!(!shows(&terminal, "Do"));
    assert!(!shows(&terminal, "elsewhere"));
}

#[gpui_kit::test]
async fn a_file_dropped_on_a_terminal_from_another_computer_is_uploaded_first(
    cx: &mut TestAppContext,
) {
    use gpui_kit::{ExternalPaths, FileDropEvent, VisualTestContext};

    let local = tempfile::tempdir().unwrap();
    let notes = local.path().join("notes.txt");
    std::fs::write(&notes, "check line 42\n").unwrap();

    let terminal = sample::interface("printf 'Agent> '");
    let mut user = in_terminal(idle(), Some(terminal.clone()), cx).await;
    user.backstage.remote_line.replace(Some(RemoteLine {
        device_id: id(77),
        service_name: "studio.example".into(),
        address: "198.51.100.12:7443".into(),
    }));

    let position = user.see(|window| window.find_all_by_role(Role::Terminal)[0].bounds().center());
    let paths = ExternalPaths([notes].into_iter().collect());
    let mut window = VisualTestContext::from_window(user.handle, user.cx);
    window.simulate_event(FileDropEvent::Entered { position, paths });
    window.simulate_event(FileDropEvent::Submit { position });
    user.cx.run_until_parked();

    assert_eq!(
        &*user.backstage.uploaded_files.borrow(),
        &[(
            Some(id(SESSION)),
            "notes.txt".into(),
            b"check line 42\n".to_vec(),
        )]
    );
    let hears = (0..300).any(|_| {
        thread::sleep(Duration::from_millis(10));
        shows(&terminal, "/srv/uploads/notes.txt")
    });
    assert!(hears);
}

fn user_waits_for_ready(terminal: &Terminal) {
    for _ in 0..300 {
        if shows(terminal, "ready") {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("terminal recorder did not become ready");
}
