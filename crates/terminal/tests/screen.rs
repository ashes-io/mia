//! What programs print, as it appears on the screen.

mod common;

use common::{lines, run, wait_for_line};
use mia_terminal::{Command, CursorShape, Exit, Palette, Rgb, Size, Terminal, Underline};

#[test]
fn a_program_prints_and_ends() {
    let terminal = run("echo hello; echo 你好 mia; exit 3");
    assert_eq!(terminal.wait(), Exit::Code(3));
    assert_eq!(lines(&terminal), ["hello", "你好 mia"]);
}

#[test]
fn a_program_that_does_not_exist_is_an_error() {
    let command = Command::new("no-such-program");
    let error = Terminal::spawn(&command, Size::default(), Palette::dark()).err();
    assert_eq!(error.expect("fails").kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn a_program_never_starts_outside_the_folder_it_was_given() {
    let command = Command::new("bash").directory("/no/such/folder");
    let error = Terminal::spawn(&command, Size::default(), Palette::dark()).err();
    assert_eq!(error.expect("fails").kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn a_program_gets_its_folder_and_environment() {
    let command = Command::new("bash")
        .args([
            "-c",
            "pwd; echo $GREETING $TERM $COLORTERM $TERM_PROGRAM; stty size",
        ])
        .directory("/usr/share")
        .env("GREETING", "hi");
    let size = Size {
        columns: 50,
        lines: 7,
        ..Size::default()
    };
    let terminal = Terminal::spawn(&command, size, Palette::dark()).expect("bash starts");
    terminal.wait();
    assert_eq!(
        lines(&terminal),
        ["/usr/share", "hi xterm-256color truecolor mia", "7 50"]
    );
}

#[test]
fn wide_and_combining_characters_take_the_cells_they_should() {
    let terminal = run(r"printf 'a中b🚀c\ne\xcc\x81x'");
    terminal.wait();
    let screen = terminal.screen();
    let places: Vec<_> = screen
        .cells
        .iter()
        .map(|cell| (cell.character, cell.column, cell.width))
        .collect();
    assert_eq!(
        places,
        [
            ('a', 0, 1),
            ('中', 1, 2),
            ('b', 3, 1),
            ('🚀', 4, 2),
            ('c', 6, 1),
            ('e', 0, 1),
            ('x', 1, 1)
        ]
    );
    assert_eq!(lines(&terminal)[1], "e\u{301}x");
}

#[test]
fn colours_come_from_the_palette_the_256_colours_and_the_program() {
    let terminal = run(concat!(
        r"printf 'a\e[31mb\e[38;5;196mc\e[38;5;244md\e[38;2;1;2;3me\e[0;42mf\e[0;7mg'",
        r"; printf '\e]4;2;rgb:12/34/56\e\\'",
    ));
    terminal.wait();
    let palette = Palette::dark();
    let screen = terminal.screen();
    let colours: Vec<_> = screen
        .cells
        .iter()
        .map(|cell| (cell.style.foreground, cell.background))
        .collect();
    let rgb = |r, g, b| Rgb { r, g, b };
    assert_eq!(
        colours,
        [
            (palette.foreground, None),
            (palette.ansi[1], None),
            (rgb(255, 0, 0), None),
            (rgb(128, 128, 128), None),
            (rgb(1, 2, 3), None),
            // The program redefined green after printing with it.
            (palette.foreground, Some(rgb(0x12, 0x34, 0x56))),
            (palette.background, Some(palette.foreground)),
        ]
    );
}

#[test]
fn text_styles_are_kept_apart() {
    let terminal = run(concat!(
        r"printf '\e[1mb\e[0;3mi\e[0;9ms\e[0;4mu\e[0;4:3mc\e[0;4:2md",
        r"\e[0;4:4mo\e[0;4:5;58;2;9;8;7ma\e[0;8mh\e[0mp'",
    ));
    terminal.wait();
    let screen = terminal.screen();
    let style = |character| {
        screen
            .cells
            .iter()
            .find(|cell| cell.character == character)
            .expect("printed")
            .style
    };
    assert!(style('b').bold && !style('p').bold);
    assert!(style('i').italic && !style('p').italic);
    assert!(style('s').strikeout && !style('p').strikeout);
    assert_eq!(style('p').underline, None);
    assert_eq!(style('u').underline, Some(Underline::Single));
    assert_eq!(style('c').underline, Some(Underline::Curly));
    assert_eq!(style('d').underline, Some(Underline::Double));
    assert_eq!(style('o').underline, Some(Underline::Dotted));
    assert_eq!(style('a').underline, Some(Underline::Dashed));
    assert_eq!(style('a').underline_color, Rgb { r: 9, g: 8, b: 7 });
    assert!(
        screen.cells.iter().all(|cell| cell.character != 'h'),
        "hidden text stays hidden"
    );
}

#[test]
fn the_cursor_has_the_place_and_style_the_program_chose() {
    let cursor = |script| {
        let terminal = run(script);
        terminal.wait();
        terminal.screen().cursor.map(|cursor| {
            (
                cursor.line,
                cursor.column,
                cursor.width,
                cursor.shape,
                cursor.blinking,
            )
        })
    };
    assert_eq!(
        cursor("printf 'ab'"),
        Some((0, 2, 1, CursorShape::Block, false))
    );
    assert_eq!(
        cursor(r"printf '\nab\e[5 q'"),
        Some((1, 2, 1, CursorShape::Bar, true))
    );
    assert_eq!(
        cursor(r"printf 'ab\e[4 q'"),
        Some((0, 2, 1, CursorShape::Underline, false))
    );
    assert_eq!(
        cursor(r"printf 'ab中\e[2D'"),
        Some((0, 2, 2, CursorShape::Block, false))
    );
    // Programs that draw their own still say where input methods belong.
    assert_eq!(
        cursor(r"printf 'ab\e[?25l'"),
        Some((0, 2, 1, CursorShape::Hidden, false))
    );
}

#[test]
fn the_alternate_screen_leaves_the_first_one_as_it_was() {
    let terminal = run(
        r"echo before; printf '\e[?1049h\e[Hinside'; read; printf '\e[?1049l'; echo after; read",
    );
    wait_for_line(&terminal, "inside");
    assert_eq!(lines(&terminal), ["inside"]);
    terminal.type_text("\n");
    wait_for_line(&terminal, "after");
    assert_eq!(lines(&terminal), ["before", "after"]);
}
