//! Looking around in a terminal: scrolling, resizing, selecting, searching and links.

mod common;

use common::{lines, run, run_in, wait, wait_for_line};
use mia_terminal::{Direction, Half, Modifiers, Position, Scroll, SelectionKind, Size, Terminal};

fn at(line: usize, column: usize) -> Position {
    Position { line, column }
}

/// The text of the cells for which `wanted` holds.
fn marked(terminal: &Terminal, wanted: impl Fn(&mia_terminal::Cell) -> bool) -> String {
    let screen = terminal.screen();
    screen
        .cells
        .iter()
        .filter(|cell| wanted(cell))
        .map(|cell| cell.character)
        .collect()
}

#[test]
fn earlier_output_can_be_scrolled_back_to() {
    let terminal = run_in(20, 3, "seq 1 100; read; echo more; read");
    wait_for_line(&terminal, "100");
    assert_eq!(lines(&terminal), ["99", "100"]);
    let position = |terminal: &Terminal| {
        let screen = terminal.screen();
        (screen.scrolled, screen.history)
    };
    assert_eq!(position(&terminal), (0, 98));

    terminal.scroll(Scroll::Lines(2));
    assert_eq!(lines(&terminal), ["97", "98", "99"]);
    assert_eq!(
        terminal.screen().cursor,
        None,
        "the cursor is below what is shown"
    );
    terminal.scroll(Scroll::Pages(1));
    assert_eq!(lines(&terminal), ["94", "95", "96"]);
    terminal.scroll(Scroll::Top);
    assert_eq!(
        (lines(&terminal)[0].as_str(), position(&terminal)),
        ("1", (98, 98))
    );
    terminal.scroll(Scroll::Bottom);
    terminal.scroll(Scroll::Lines(1));

    // New output does not move what is being read, and typing returns to it.
    let before = lines(&terminal);
    terminal.scroll(Scroll::Lines(1));
    terminal.scroll(Scroll::Lines(-1));
    assert_eq!(lines(&terminal), before);
    terminal.type_text("\n");
    wait_for_line(&terminal, "more");
    assert_eq!(terminal.screen().scrolled, 0);
}

#[test]
fn reading_earlier_output_is_not_disturbed_by_new_output() {
    let terminal = run_in(20, 3, "seq 1 100; sleep 0.2; seq 101 200; read");
    wait_for_line(&terminal, "100");
    terminal.scroll(Scroll::Lines(50));
    let before = lines(&terminal);
    wait(&terminal, |terminal| terminal.screen().history == 198);
    assert_eq!(lines(&terminal), before);
}

#[test]
fn the_wheel_scrolls_the_view_or_the_program() {
    let none = Modifiers::default();
    let terminal = run_in(20, 3, "seq 1 100; read");
    wait_for_line(&terminal, "100");
    terminal.wheel(2, at(0, 0), none);
    assert_eq!(lines(&terminal), ["97", "98", "99"]);
    terminal.wheel(-2, at(0, 0), none);
    assert_eq!(lines(&terminal), ["99", "100"]);

    // A full-screen program without mouse support gets an arrow key for every line.
    // One with it gets a report for every notch, which is three lines.
    let received = |modes: &str, line: &str| {
        let script = format!(r"stty raw -echo; printf '{modes}ready\r\n'; exec cat -vT");
        let terminal = run_in(60, 3, &script);
        wait_for_line(&terminal, "ready");
        for lines in [2, 1, 3, -1, -2] {
            terminal.wheel(lines, at(0, 0), none);
        }
        wait_for_line(&terminal, line);
    };
    received(r"\e[?1049h\e[H", "^[[A^[[A^[[A^[[A^[[A^[[A^[[B^[[B^[[B");
    received(
        r"\e[?1049h\e[H\e[?1h",
        "^[OA^[OA^[OA^[OA^[OA^[OA^[OB^[OB^[OB",
    );
    received(
        r"\e[?1049h\e[H\e[?1000h\e[?1006h",
        "^[[<64;1;1M^[[<64;1;1M^[[<65;1;1M",
    );
}

#[test]
fn a_resize_reaches_the_program_and_wraps_long_lines_again() {
    let terminal = run_in(
        20,
        4,
        "trap 'stty size' WINCH; echo 0123456789; while :; do read -t 0.05; done",
    );
    wait_for_line(&terminal, "0123456789");
    let size = Size {
        columns: 6,
        lines: 8,
        cell_width: 9,
        cell_height: 20,
    };
    terminal.resize(size);
    wait_for_line(&terminal, "8 6");
    terminal.scroll(Scroll::Top);
    assert_eq!(lines(&terminal)[..2], ["012345", "6789"]);
    assert_eq!(terminal.size(), size);
    // Too small to hold anything: the emulator keeps a little.
    terminal.resize(Size {
        columns: 0,
        lines: 0,
        ..size
    });
    assert_eq!((terminal.size().columns, terminal.size().lines), (2, 1));
}

#[test]
fn programs_can_ask_for_the_size_in_pixels_and_for_colours() {
    let ask = |question: &str| {
        let script = format!(r"stty raw -echo; printf '{question}'; exec cat -vT");
        let terminal = run_in(60, 5, &script);
        wait(&terminal, |terminal| !lines(terminal).is_empty());
        lines(&terminal)[0].clone()
    };
    assert_eq!(ask(r"\e[14t"), "^[[4;90;480t");
    assert_eq!(ask(r"\e]11;?\e\\"), r"^[]11;rgb:1212/1313/1515^[\");
}

#[test]
fn text_is_selected_by_cells_words_and_lines() {
    let terminal = run("echo 'select 中文 me, now'; echo second; read");
    wait_for_line(&terminal, "second");

    terminal.select(SelectionKind::Cells, at(0, 3), Half::Left);
    terminal.extend_selection(at(0, 8), Half::Left);
    // Half of a wide character selects all of it.
    assert_eq!(terminal.selected_text().as_deref(), Some("ect 中"));
    assert_eq!(marked(&terminal, |cell| cell.selected), "ect 中");

    terminal.select(SelectionKind::Words, at(0, 13), Half::Left);
    assert_eq!(terminal.selected_text().as_deref(), Some("me"));
    terminal.extend_selection(at(0, 17), Half::Left);
    assert_eq!(terminal.selected_text().as_deref(), Some("me, now"));

    terminal.select(SelectionKind::Lines, at(0, 1), Half::Left);
    terminal.extend_selection(at(1, 1), Half::Left);
    assert_eq!(
        terminal.selected_text().as_deref(),
        Some("select 中文 me, now\nsecond\n")
    );

    // A click alone selects nothing, and typing ends a selection.
    terminal.select(SelectionKind::Cells, at(0, 3), Half::Left);
    assert_eq!(terminal.selected_text(), None);
    terminal.extend_selection(at(0, 5), Half::Right);
    assert_eq!(terminal.selected_text().as_deref(), Some("ect"));
    terminal.type_text("x");
    assert_eq!(terminal.selected_text(), None);
}

#[test]
fn chinese_words_end_at_chinese_punctuation() {
    let terminal = run("echo '见「文档」，再说。'; read");
    wait_for_line(&terminal, "见「文档」，再说。");
    terminal.select(SelectionKind::Words, at(0, 4), Half::Left);
    assert_eq!(terminal.selected_text().as_deref(), Some("文档"));
}

#[test]
fn a_wrapped_line_is_copied_as_one() {
    let terminal = run_in(10, 5, "echo 0123456789abcdef; echo next; read");
    wait_for_line(&terminal, "next");
    terminal.select(SelectionKind::Cells, at(0, 8), Half::Left);
    terminal.extend_selection(at(2, 3), Half::Right);
    assert_eq!(terminal.selected_text().as_deref(), Some("89abcdef\nnext"));
}

#[test]
fn a_search_marks_every_match_and_walks_through_them() {
    let terminal = run_in(20, 3, "seq 1 50; echo 'a.b A.B aXb'; read");
    wait_for_line(&terminal, "a.b A.B aXb");
    let found = |terminal: &Terminal| marked(terminal, |cell| cell.found);
    let selected = |terminal: &Terminal| {
        (
            lines(terminal),
            terminal.selected_text().unwrap_or_default(),
        )
    };

    // Plain text, in any case unless the search has capitals.
    terminal.search("a.b");
    assert_eq!(found(&terminal), "a.bA.B");
    terminal.search("A.B");
    assert_eq!(found(&terminal), "A.B");

    terminal.search("4");
    assert_eq!(found(&terminal), "", "49 is just above");
    assert!(terminal.find(Direction::Up));
    assert_eq!(
        selected(&terminal),
        (
            vec!["49".into(), "50".into(), "a.b A.B aXb".into()],
            "4".into()
        )
    );
    assert!(terminal.find(Direction::Up));
    assert_eq!(lines(&terminal)[0], "48");
    assert!(terminal.find(Direction::Down));
    assert!(terminal.find(Direction::Down), "starts again from the top");
    assert_eq!(lines(&terminal)[0], "4");

    terminal.search("nowhere");
    assert!(!terminal.find(Direction::Up));
    terminal.search("");
    assert!(!terminal.find(Direction::Up));
    assert_eq!(found(&terminal), "");
}

#[test]
fn links_are_found_where_the_mouse_points() {
    let terminal = run_in(
        30,
        8,
        concat!(
            "echo 'see (https://a.example/x_(y)).'; ",
            "echo '见 https://b.example/路径，看'; ",
            r"printf '\e]8;;https://c.example/\e\\docs\e]8;;\e\\ plain\n'; ",
            "echo 'https://d.example/long/enough/to/wrap'; read",
        ),
    );
    wait_for_line(&terminal, "to/wrap");
    let link = |line, column| terminal.link_at(at(line, column)).map(|link| link.uri);
    assert_eq!(link(0, 10).as_deref(), Some("https://a.example/x_(y)"));
    assert_eq!(link(0, 2), None);
    assert_eq!(
        link(0, 28),
        None,
        "the closing bracket belongs to the sentence"
    );
    assert_eq!(link(1, 22).as_deref(), Some("https://b.example/路径"));
    assert_eq!(link(1, 25), None);
    assert_eq!(link(2, 1).as_deref(), Some("https://c.example/"));
    assert_eq!(link(2, 6), None);
    assert_eq!(
        link(4, 3).as_deref(),
        Some("https://d.example/long/enough/to/wrap")
    );
    assert_eq!(link(7, 0), None);
    assert_eq!(link(99, 99), None);

    let cells = terminal.link_at(at(2, 1)).expect("a link").cells;
    assert_eq!(cells, [at(2, 0), at(2, 1), at(2, 2), at(2, 3)]);
    let wrapped = terminal.link_at(at(3, 0)).expect("a link").cells;
    assert_eq!(
        (wrapped.len(), wrapped[29], wrapped[30]),
        (37, at(3, 29), at(4, 0))
    );
}

#[test]
fn a_closed_program_can_still_be_read_and_searched() {
    let terminal = run_in(20, 3, r"printf '\e[?1000h'; seq 1 50");
    terminal.wait();
    // Whatever it asked of the mouse no longer counts.
    terminal.wheel(5, at(0, 0), Modifiers::default());
    assert_eq!(terminal.screen().scrolled, 5);
    terminal.search("7");
    assert!(terminal.find(Direction::Up));
    assert_eq!(terminal.selected_text().as_deref(), Some("7"));
}
