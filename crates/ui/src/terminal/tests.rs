//! The pane in a simulated window, showing real programs.

use std::{
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, ClipboardItem, ElementInputHandler, Entity, Focusable as _,
    Modifiers, MouseButton, Pixels, Point, Role, ScrollDelta, TestAppContext, WindowOptions,
    component::ThemeMode,
    point, px, size,
    test::{TestEventExt as _, TestInput, TestQueryExt as _, TestWindowExt as _},
};
use mia_terminal::{Command, Palette, Size, Terminal};

use super::{TerminalPane, TerminalPaneEvent, TerminalTheme};
use crate::ActiveLanguage as _;

/// How wide and high a cell is.
const CELL: (f32, f32) = (7., 18.);

/// How large a window is whose pane has so many cells.
fn window_of(columns: usize, lines: usize) -> gpui_kit::Size<Pixels> {
    size(
        px(CELL.0 * columns as f32 + 20.),
        px(CELL.1 * lines as f32 + 16.),
    )
}

/// A window that is filled by a pane of 60 by 10 cells.
struct Shown {
    window: AnyWindowHandle,
    pane: Entity<TerminalPane>,
    terminal: Arc<Terminal>,
    cx: TestAppContext,
}

fn start(script: &str) -> Arc<Terminal> {
    let command = Command::new("bash").args(["-c", script]);
    let terminal = Terminal::spawn(&command, Size::default(), Palette::dark());
    Arc::new(terminal.expect("bash starts"))
}

/// Shows a program that writes down every byte it receives, after asking for `modes`.
async fn show_recorder(modes: &str, cx: &mut TestAppContext) -> Shown {
    let script = format!(r"stty raw -echo; printf '{modes}ready\r\n'; exec cat -vT");
    let mut shown = show(&start(&script), cx).await;
    shown.wait_for_line("ready");
    shown
}

async fn show(terminal: &Arc<Terminal>, cx: &mut TestAppContext) -> Shown {
    // Programs answer from threads of their own.
    cx.executor().allow_parking();
    cx.update(crate::init);
    let shown = terminal.clone();
    let opening = cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let pane = cx.new(|cx| {
                TerminalPane::new(
                    shown,
                    TerminalTheme::of(ThemeMode::Dark, cx.language()),
                    window,
                    cx,
                )
            });
            window.focus(&pane.focus_handle(cx), cx);
            pane
        })
    });
    let window = opening.await.expect("window opens");
    let pane = window.root(cx).expect("window is open");
    let window = window.into();
    cx.simulate_window_resize(window, window_of(60, 10));
    let mut shown = Shown {
        window,
        pane,
        terminal: terminal.clone(),
        cx: cx.clone(),
    };
    shown.wait(|terminal| (terminal.size().columns, terminal.size().lines) == (60, 10));
    shown
}

/// The middle of a cell in the window.
fn cell(line: usize, column: usize) -> Point<Pixels> {
    point(
        px(10. + CELL.0 * (column as f32 + 0.5)),
        px(8. + CELL.1 * (line as f32 + 0.5)),
    )
}

fn lines(terminal: &Terminal) -> Vec<String> {
    let screen = terminal.screen();
    let mut lines = vec![String::new(); screen.lines];
    for cell in &screen.cells {
        let line = &mut lines[cell.line];
        let width: usize = line
            .chars()
            .map(|shown| if shown > '\u{2fff}' { 2 } else { 1 })
            .sum();
        line.extend(std::iter::repeat_n(' ', cell.column - width));
        line.push(cell.character);
    }
    lines
        .iter()
        .map(|line| line.trim_end().to_owned())
        .collect()
}

impl Shown {
    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
    ) -> R {
        self.cx
            .update_window(self.window, |_, window, cx| update(window, cx))
            .expect("window")
    }

    #[track_caller]
    fn wait(&mut self, ready: impl Fn(&Terminal) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.cx.run_until_parked();
            self.update(|window, cx| window.render_frame(cx));
            if ready(&self.terminal) {
                return;
            }
            if Instant::now() > deadline {
                panic!(
                    "gave up waiting; the screen shows {:#?}",
                    lines(&self.terminal)
                );
            }
            sleep(Duration::from_millis(5));
        }
    }

    #[track_caller]
    fn wait_for_line(&mut self, line: &str) {
        self.wait(|terminal| lines(terminal).iter().any(|shown| shown == line));
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.update(|window, cx| {
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
            window.pointer_up(to, MouseButton::Left, cx);
        });
    }

    fn clipboard(&self) -> Option<String> {
        self.cx.read_from_clipboard()?.text()
    }
}

#[gpui_kit::test]
async fn keys_and_text_reach_the_program(cx: &mut TestAppContext) {
    let mut shown = show_recorder("", cx).await;
    let window = shown.window;
    shown.cx.simulate_input(window, "hi Ab1!");
    shown
        .cx
        .simulate_keystrokes(window, "tab shift-tab ctrl-c up escape alt-b enter");
    shown.wait_for_line("hi Ab1!^I^[[Z^C^[[A^[^[b^M");
}

#[gpui_kit::test]
async fn held_and_released_keys_reach_programs_that_ask(cx: &mut TestAppContext) {
    let mut shown = show_recorder(r"\e[>3u", cx).await;
    shown.update(|window, cx| {
        window.key_down("up", false, cx);
        window.key_down("up", true, cx);
        window.key_up("up", cx);
        window.key_down("shift-enter", false, cx);
    });
    shown.wait_for_line("^[[A^[[1;1:2A^[[1;1:3A^[[13;2u");
}

#[gpui_kit::test]
async fn composed_text_reaches_the_program_only_when_it_is_finished(cx: &mut TestAppContext) {
    let mut shown = show_recorder("", cx).await;
    let pane = shown.pane.clone();
    shown.update(|window, cx| {
        let mut input = TestInput::new(ElementInputHandler::new(Default::default(), pane), window);
        input.compose_text(None, "ni hao", None, cx);
        assert_eq!(input.marked_text_range(cx), Some(0..6));
        input.commit_text("你好", cx);
        assert_eq!(input.marked_text_range(cx), None);
        input.commit_text("!", cx);
    });
    // As `cat -v` writes the six bytes of 你好.
    shown.wait_for_line("M-dM-=M- M-eM-%M-=!");
}

#[gpui_kit::test]
async fn the_program_fills_the_pane(cx: &mut TestAppContext) {
    let terminal = start("while :; do stty size; sleep 0.02; done");
    let mut shown = show(&terminal, cx).await;
    shown.wait_for_line("10 60");
    let window = shown.window;
    // Part of a cell is not a cell.
    let smaller = window_of(30, 5) + size(px(6.), px(17.));
    shown.cx.simulate_window_resize(window, smaller);
    shown.wait_for_line("5 30");
}

#[gpui_kit::test]
async fn dragging_selects_text_to_copy(cx: &mut TestAppContext) {
    let mut shown = show(&start("echo 'select 中文 me'; read"), cx).await;
    shown.wait_for_line("select 中文 me");
    shown.drag(
        cell(0, 0) - point(px(3.), px(0.)),
        cell(0, 9) + point(px(3.), px(0.)),
    );
    assert_eq!(
        shown.terminal.selected_text().as_deref(),
        Some("select 中文")
    );
    let primary = shown
        .cx
        .update(|cx| cx.read_from_primary())
        .and_then(|item| item.text());
    assert_eq!(primary.as_deref(), Some("select 中文"));
    assert_eq!(shown.clipboard(), None);
    let window = shown.window;
    shown.cx.simulate_keystrokes(window, "ctrl-shift-c");
    assert_eq!(shown.clipboard().as_deref(), Some("select 中文"));
}

#[gpui_kit::test]
async fn a_drag_beyond_the_edge_scrolls_and_goes_on_selecting(cx: &mut TestAppContext) {
    let mut shown = show(&start("seq 1 50; read"), cx).await;
    shown.wait_for_line("50");
    shown.update(|window, cx| {
        window.pointer_down(cell(8, 1), MouseButton::Left, cx);
        window.pointer_move(point(px(10.), px(-30.)), Some(MouseButton::Left), cx);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown.terminal.screen().scrolled < 20 {
        assert!(Instant::now() < deadline, "did not scroll");
        shown.cx.executor().advance_clock(Duration::from_millis(50));
        shown.cx.run_until_parked();
    }
    shown.update(|window, cx| {
        window.pointer_up(point(px(10.), px(-30.)), MouseButton::Left, cx);
    });
    let selected = shown.terminal.selected_text().expect("a selection");
    assert!(
        selected.lines().count() > 20 && selected.ends_with("49\n50"),
        "{selected}"
    );
    let scrolled = shown.terminal.screen().scrolled;
    shown.cx.executor().advance_clock(Duration::from_secs(1));
    shown.cx.run_until_parked();
    assert_eq!(
        shown.terminal.screen().scrolled,
        scrolled,
        "it stops with the drag"
    );
}

#[gpui_kit::test]
async fn pasting_and_copying_use_the_clipboard(cx: &mut TestAppContext) {
    let mut shown = show_recorder(r"\e[?2004h", cx).await;
    let window = shown.window;
    shown
        .cx
        .write_to_clipboard(ClipboardItem::new_string("two words".into()));
    shown.cx.simulate_keystrokes(window, "ctrl-shift-v");
    shown.wait_for_line("^[[200~two words^[[201~");
    shown
        .cx
        .update(|cx| cx.write_to_primary(ClipboardItem::new_string("middle".into())));
    shown.update(|window, cx| {
        window.pointer_down(cell(5, 5), MouseButton::Middle, cx);
        window.pointer_up(cell(5, 5), MouseButton::Middle, cx);
    });
    shown.wait_for_line("^[[200~two words^[[201~^[[200~middle^[[201~");
    // A program can copy too.
    let mut shown = show(&start(r"sleep 0.1; printf '\e]52;c;5L2g5aW9\a'; read"), cx).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown.clipboard().as_deref() != Some("你好") {
        assert!(Instant::now() < deadline, "nothing copied");
        shown.wait(|_| true);
        sleep(Duration::from_millis(5));
    }
}

#[gpui_kit::test]
async fn a_program_that_wants_the_mouse_gets_all_of_a_drag(cx: &mut TestAppContext) {
    let mut shown = show_recorder(r"\e[?1002h\e[?1006h", cx).await;
    shown.update(|window, cx| {
        window.pointer_down(cell(2, 3), MouseButton::Left, cx);
        window.pointer_move(cell(2, 5), Some(MouseButton::Left), cx);
        // Beyond the edge the drag goes on at the nearest cell.
        window.pointer_move(cell(3, 99), Some(MouseButton::Left), cx);
        window.pointer_up(cell(3, 99), MouseButton::Left, cx);
    });
    shown.wait_for_line("^[[<0;4;3M^[[<32;6;3M^[[<32;60;4M^[[<0;60;4m");
    assert_eq!(shown.terminal.selected_text(), None);
}

#[gpui_kit::test]
async fn the_wheel_and_the_keyboard_scroll_back(cx: &mut TestAppContext) {
    let mut shown = show(&start("seq 1 50; read"), cx).await;
    shown.wait_for_line("50");
    let window = shown.window;
    let mut scroll = |lines| {
        shown.update(|window, cx| {
            window.scroll("terminal", ScrollDelta::Lines(point(0., lines)), cx);
        });
        shown.terminal.screen().scrolled
    };
    assert_eq!(scroll(3.), 3);
    assert_eq!(scroll(0.5), 3);
    assert_eq!(scroll(0.5), 4, "parts of a line add up");
    assert_eq!(scroll(-1.), 3);
    shown.cx.simulate_keystrokes(window, "shift-pageup");
    assert_eq!(shown.terminal.screen().scrolled, 13);
    shown
        .cx
        .simulate_keystrokes(window, "shift-pagedown shift-pagedown");
    assert_eq!(shown.terminal.screen().scrolled, 0);

    // Without anything to scroll back to, the keys are the program's.
    let mut shown = show_recorder("", cx).await;
    let window = shown.window;
    shown.cx.simulate_keystrokes(window, "shift-pageup");
    shown.wait_for_line("^[[5;2~");
}

#[gpui_kit::test]
async fn a_link_is_opened_with_control_and_a_click(cx: &mut TestAppContext) {
    let mut shown = show(&start("echo 'see https://a.example/x now'; read"), cx).await;
    shown.wait_for_line("see https://a.example/x now");
    let pane = shown.pane.clone();
    let mut events = shown.cx.events(&pane);
    let click = |shown: &mut Shown, column, modifiers| {
        shown.update(|window, cx| {
            window.change_modifiers(modifiers, cx);
            window.pointer_down(cell(0, column), MouseButton::Left, cx);
            window.pointer_up(cell(0, column), MouseButton::Left, cx);
        });
    };
    click(&mut shown, 8, Modifiers::default());
    click(&mut shown, 1, Modifiers::control());
    assert!(events.try_recv().is_err());
    click(&mut shown, 8, Modifiers::control());
    let opened = TerminalPaneEvent::OpenLink("https://a.example/x".into());
    assert_eq!(events.try_recv(), Ok(opened));
}

#[gpui_kit::test]
async fn text_can_be_found_in_earlier_output(cx: &mut TestAppContext) {
    let mut shown = show(&start("seq 1 50; read; echo typed"), cx).await;
    shown.wait_for_line("50");
    let window = shown.window;
    let selected = |shown: &Shown| {
        let line = lines(&shown.terminal);
        let screen = shown.terminal.screen();
        let found = screen.cells.iter().find(|cell| cell.selected)?;
        Some(line[found.line].clone())
    };
    shown.cx.simulate_keystrokes(window, "ctrl-shift-f");
    shown.wait(|_| true);
    shown.cx.simulate_input(window, "3");
    shown.wait(|_| true);
    assert_eq!(selected(&shown).as_deref(), Some("43"));
    shown.cx.simulate_keystrokes(window, "enter");
    assert_eq!(selected(&shown).as_deref(), Some("39"));
    shown.cx.simulate_keystrokes(window, "shift-enter");
    assert_eq!(selected(&shown).as_deref(), Some("43"));
    // Closing it gives the keyboard back to the program.
    shown.cx.simulate_keystrokes(window, "escape");
    shown.wait(|terminal| terminal.screen().cells.iter().all(|cell| !cell.found));
    shown.cx.simulate_keystrokes(window, "enter");
    shown.wait_for_line("typed");
}

#[gpui_kit::test]
async fn a_pane_can_be_closed_and_opened_again(cx: &mut TestAppContext) {
    let terminal = start("read; echo one; read; echo two; read");
    let mut shown = show(&terminal, cx).await;
    let window = shown.window;
    shown.cx.simulate_keystrokes(window, "enter");
    shown.wait_for_line("one");
    shown.update(|window, _| window.remove_window());
    drop(shown);
    // Lets go of what nobody holds any more.
    cx.update(|_| ());
    cx.run_until_parked();
    assert_eq!(
        Arc::strong_count(&terminal),
        1,
        "nothing of the pane is left"
    );
    assert_eq!(terminal.exit(), None);

    let mut shown = show(&terminal, cx).await;
    shown.wait_for_line("one");
    let window = shown.window;
    shown.cx.simulate_keystrokes(window, "enter");
    shown.wait_for_line("two");
}

#[gpui_kit::test]
async fn the_pane_is_named_after_the_programs_title(cx: &mut TestAppContext) {
    let mut shown = show(&start(r"printf '\e]0;π - mia\a'; read"), cx).await;
    shown.wait(|terminal| terminal.title().is_some());
    shown.wait(|_| true);
    shown.update(|window, _| {
        let pane = window.find_by_label("π - mia");
        assert_eq!(pane.role(), Some(Role::Terminal));
    });
}
