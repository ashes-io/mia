//! Writes down how a terminal is, as output that makes a new one the same.
//!
//! shortcut: what the emulator does not tell or cannot be told is not among it. That is tab stops
//! that a program has set, titles it has put aside, the keyboard modes below the present one, the
//! cursor it has saved on the other screen, one outside of the lines it should keep to, and half
//! a wide character. A program that uses these again after someone has begun to look on may be
//! shown a little wrong until it draws anew.

use std::{fmt::Write as _, mem};

use alacritty_terminal::{
    Term,
    grid::{Cursor, Dimensions as _, Grid, Row},
    index::{Column, Line, Point},
    term::{
        TermMode,
        cell::{Cell, Flags, Hyperlink},
    },
    vte::ansi::{CharsetIndex, Color, CursorShape, CursorStyle, NamedColor, StandardCharset},
};

use crate::{screen::character, status::Observer, terminal::Listener};

/// The modes that are set and reset by a number.
const MODES: [(TermMode, &str); 14] = [
    (TermMode::APP_CURSOR, "?1"),
    (TermMode::LINE_WRAP, "?7"),
    (TermMode::SHOW_CURSOR, "?25"),
    (TermMode::MOUSE_REPORT_CLICK, "?1000"),
    (TermMode::MOUSE_DRAG, "?1002"),
    (TermMode::MOUSE_MOTION, "?1003"),
    (TermMode::FOCUS_IN_OUT, "?1004"),
    (TermMode::UTF8_MOUSE, "?1005"),
    (TermMode::SGR_MOUSE, "?1006"),
    (TermMode::ALTERNATE_SCROLL, "?1007"),
    (TermMode::URGENCY_HINTS, "?1042"),
    (TermMode::BRACKETED_PASTE, "?2004"),
    (TermMode::INSERT, "4"),
    (TermMode::LINE_FEED_NEW_LINE, "20"),
];

/// How the keyboard is reported, with the values that a program adds up.
const KEYBOARD: [(TermMode, u8); 5] = [
    (TermMode::DISAMBIGUATE_ESC_CODES, 1),
    (TermMode::REPORT_EVENT_TYPES, 2),
    (TermMode::REPORT_ALTERNATE_KEYS, 4),
    (TermMode::REPORT_ALL_KEYS_AS_ESC, 8),
    (TermMode::REPORT_ASSOCIATED_TEXT, 16),
];

/// The output that a new terminal of the same size has to read.
pub fn likeness(term: &mut Term<Listener>, observer: &Observer) -> Vec<u8> {
    let mode = *term.mode();
    let mut pen = Pen::default();
    for index in 0..alacritty_terminal::term::color::COUNT {
        let Some(color) = term.colors()[index] else {
            continue;
        };
        // The foreground, the background and the cursor come after the indexed ones.
        let which = match index {
            0..256 => format!("4;{index}"),
            256..259 => (index - 246).to_string(),
            _ => continue,
        };
        let (r, g, b) = (color.r, color.g, color.b);
        pen.write(format_args!("\x1b]{which};#{r:02x}{g:02x}{b:02x}\x1b\\"));
    }

    behind(term, |grid| {
        pen.draw(grid, false);
        pen.put_cursor(grid, &grid.cursor, 0);
        pen.write(format_args!("\x1b[?1049h"));
    });
    let grid = term.grid();
    // This may write to a line, so it comes before what the line really has.
    pen.put_cursor(grid, &grid.saved_cursor, 0);
    pen.write(format_args!("\x1b7"));
    pen.look(Look::default());
    pen.write(format_args!("\x1b[2K\x1b[H"));
    pen.draw(grid, mode.contains(TermMode::ALT_SCREEN));

    let mut first = 0;
    if let Some((top, bottom)) = observer.region {
        let bottom = bottom.map(|line| line.to_string()).unwrap_or_default();
        pen.write(format_args!("\x1b[{top};{bottom}r"));
        if mode.contains(TermMode::ORIGIN) {
            first = usize::from(top) - 1;
        }
    }
    if mode.contains(TermMode::ORIGIN) {
        pen.write(format_args!("\x1b[?6h"));
    }
    pen.put_cursor(grid, &grid.cursor, first);
    if observer.is_shifted {
        pen.write(format_args!("\x0e"));
    }

    for (it, number) in MODES {
        let is_set = mode.contains(it);
        if is_set != TermMode::default().contains(it) {
            pen.write(format_args!(
                "\x1b[{number}{}",
                if is_set { 'h' } else { 'l' }
            ));
        }
    }
    if mode.contains(TermMode::APP_KEYPAD) {
        pen.write(format_args!("\x1b="));
    }
    let keyboard = KEYBOARD.iter().filter(|(it, _)| mode.contains(*it));
    let keyboard: u8 = keyboard.map(|(_, value)| value).sum();
    if keyboard > 0 {
        pen.write(format_args!("\x1b[>{keyboard}u"));
    }
    let style = term.cursor_style();
    if style != CursorStyle::default() {
        let shape = match style.shape {
            CursorShape::Underline => 4,
            CursorShape::Beam => 6,
            _ => 2,
        };
        pen.write(format_args!("\x1b[{} q", shape - u8::from(style.blinking)));
    }
    pen.written.into_bytes()
}

/// Looks at the screen to which the program goes back from the alternate one, if it is on that.
pub fn behind<T>(term: &mut Term<Listener>, look: impl FnOnce(&Grid<Cell>) -> T) -> Option<T> {
    if !term.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    // Going back to it clears it.
    let alternate = term.grid().clone();
    term.swap_alt();
    let seen = look(term.grid());
    term.swap_alt();
    *term.grid_mut() = alternate;
    Some(seen)
}

/// Writes, and knows how the terminal that reads it would go on.
#[derive(Default)]
struct Pen {
    written: String,
    look: Look,
    charsets: [StandardCharset; 4],
}

/// How a cell looks, apart from what is in it.
#[derive(Clone, PartialEq)]
struct Look {
    foreground: Color,
    background: Color,
    underline: Option<Color>,
    flags: Flags,
    link: Option<Hyperlink>,
}

impl Default for Look {
    fn default() -> Self {
        Self::of(&Cell::default())
    }
}

impl Look {
    fn of(cell: &Cell) -> Self {
        let about_place = Flags::WRAPLINE
            | Flags::WIDE_CHAR
            | Flags::WIDE_CHAR_SPACER
            | Flags::LEADING_WIDE_CHAR_SPACER;
        Self {
            foreground: cell.fg,
            background: cell.bg,
            underline: cell.underline_color(),
            flags: cell.flags - about_place,
            link: cell.hyperlink(),
        }
    }
}

impl Pen {
    fn write(&mut self, what: std::fmt::Arguments) {
        self.written
            .write_fmt(what)
            .expect("a string takes everything");
    }

    /// Draws everything from the first line that has scrolled away to the last on the screen.
    /// `is_colored` says that the empty lines may have some color already.
    fn draw(&mut self, grid: &Grid<Cell>, is_colored: bool) {
        let (columns, last) = (grid.columns(), grid.bottommost_line());
        let mut goes_on = false;
        let mut line = grid.topmost_line();
        self.charsets([StandardCharset::Ascii; 4]);
        while line <= last {
            let row = &grid[line];
            let is_wrapped = row[Column(columns - 1)].flags.contains(Flags::WRAPLINE);
            let is_blank = |column: &usize| {
                let cell = &row[Column(*column)];
                matches!(cell.c, ' ' | '\t') && has_no_look(cell)
            };
            let mut end = columns - (0..columns).rev().take_while(is_blank).count();
            if is_wrapped {
                end = columns;
            } else if goes_on {
                // The line breaks only when there is something to go on with.
                end = end.max(1);
            }
            // A wide character that does not fit any more leaves the last cell free by itself, and
            // gives it its own look.
            let breaks_early = is_wrapped && line < last && {
                let (free, next) = (&row[Column(columns - 1)], &grid[Line(line.0 + 1)]);
                free.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
                    && matches!(character(next, 0), Some((_, 2)))
                    && Look::of(free) == Look::of(&next[Column(0)])
            };
            if breaks_early {
                end -= 1;
            }
            for column in 0..end {
                self.put(row, column);
            }
            if !is_wrapped || line == last {
                self.look(Look::default());
                if (goes_on || is_colored) && end < columns {
                    // A line that is begun by a break has the color of what comes first.
                    self.written.push_str("\x1b[K");
                }
                if line < last {
                    self.written.push_str("\r\n");
                }
            }
            goes_on = is_wrapped;
            line += 1;
        }
    }

    /// Writes what a cell shows.
    fn put(&mut self, row: &Row<Cell>, column: usize) {
        if let Some((character, _)) = character(row, column) {
            let cell = &row[Column(column)];
            self.look(Look::of(cell));
            self.written.push(character);
            self.written.extend(cell.zerowidth().unwrap_or_default());
        }
    }

    /// Puts the cursor where it is in `grid`, counted from the `first` line, with all that it
    /// brings along for what is written next.
    fn put_cursor(&mut self, grid: &Grid<Cell>, cursor: &Cursor<Cell>, first: usize) {
        self.charsets([StandardCharset::Ascii; 4]);
        let Point { line, mut column } = cursor.point;
        let is_spacer = grid[line][column].flags.contains(Flags::WIDE_CHAR_SPACER);
        if cursor.input_needs_wrap && is_spacer {
            column -= 1;
        }
        let place = ((line.0 as usize).saturating_sub(first) + 1, column.0 + 1);
        self.write(format_args!("\x1b[{};{}H", place.0, place.1));
        if cursor.input_needs_wrap {
            // Only what is written there brings it to the end of the line, and not beyond.
            self.put(&grid[line], column.0);
        }
        self.look(Look::of(&cursor.template));
        use CharsetIndex::{G0, G1, G2, G3};
        self.charsets([G0, G1, G2, G3].map(|index| cursor.charsets[index]));
    }

    fn charsets(&mut self, charsets: [StandardCharset; 4]) {
        let old = mem::replace(&mut self.charsets, charsets);
        for ((new, old), index) in charsets.into_iter().zip(old).zip(['(', ')', '*', '+']) {
            if new != old {
                let name = match new {
                    StandardCharset::Ascii => 'B',
                    StandardCharset::SpecialCharacterAndLineDrawing => '0',
                };
                self.write(format_args!("\x1b{index}{name}"));
            }
        }
    }

    fn look(&mut self, look: Look) {
        if look == self.look {
            return;
        }
        let old = mem::replace(&mut self.look, look.clone());
        if look.link != old.link {
            match &look.link {
                Some(link) => {
                    self.write(format_args!("\x1b]8;id={};{}\x1b\\", link.id(), link.uri()));
                }
                None => self.written.push_str("\x1b]8;;\x1b\\"),
            }
        }
        if (Look { link: None, ..old })
            == (Look {
                link: None,
                ..look.clone()
            })
        {
            return;
        }
        self.written.push_str("\x1b[0");
        for (flag, number) in [
            (Flags::BOLD, "1"),
            (Flags::DIM, "2"),
            (Flags::ITALIC, "3"),
            (Flags::UNDERLINE, "4"),
            (Flags::DOUBLE_UNDERLINE, "4:2"),
            (Flags::UNDERCURL, "4:3"),
            (Flags::DOTTED_UNDERLINE, "4:4"),
            (Flags::DASHED_UNDERLINE, "4:5"),
            (Flags::INVERSE, "7"),
            (Flags::HIDDEN, "8"),
            (Flags::STRIKEOUT, "9"),
        ] {
            if look.flags.contains(flag) {
                self.write(format_args!(";{number}"));
            }
        }
        self.color(look.foreground, 30);
        self.color(look.background, 40);
        if let Some(color) = look.underline {
            self.color(color, 50);
        }
        self.written.push('m');
    }

    /// `kind` is 30 for the foreground, 40 for the background and 50 for the underline.
    fn color(&mut self, color: Color, kind: usize) {
        match color {
            Color::Named(NamedColor::Foreground | NamedColor::Background) => {}
            Color::Named(name) => {
                let index = name as usize;
                // The bright ones have numbers of their own.
                let number = if index < 8 {
                    kind + index
                } else {
                    kind + 52 + index
                };
                self.write(format_args!(";{number}"));
            }
            Color::Indexed(index) => self.write(format_args!(";{};5;{index}", kind + 8)),
            Color::Spec(it) => {
                self.write(format_args!(";{};2;{};{};{}", kind + 8, it.r, it.g, it.b));
            }
        }
    }
}

/// Whether the cell looks like one that nobody has written to.
fn has_no_look(cell: &Cell) -> bool {
    cell.zerowidth().is_none_or(<[_]>::is_empty) && Look::of(cell) == Look::default()
}
