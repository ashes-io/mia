use alacritty_terminal::{
    Term,
    grid::{Dimensions as _, Row},
    index::{Column, Point},
    term::{
        TermMode,
        cell::{self, Flags},
        point_to_viewport,
        search::Match,
    },
    vte::ansi::{self, NamedColor},
};

use crate::{
    palette::{Palette, Rgb, dim},
    terminal::Listener,
};

/// What a terminal shows at one moment, with every colour worked out.
#[derive(Clone, Debug)]
pub struct Screen {
    pub columns: usize,
    pub lines: usize,
    pub background: Rgb,
    /// The cells that differ from the empty background, in reading order.
    pub cells: Vec<Cell>,
    /// `None` while it is scrolled out of view.
    pub cursor: Option<Cursor>,
    /// Whether the mouse belongs to the program, until Shift takes it back.
    pub mouse: bool,
    /// How many lines the view is scrolled up from the newest output.
    pub scrolled: usize,
    /// How many lines there are above the newest screen.
    pub history: usize,
}

#[derive(Clone, Debug)]
pub struct Cell {
    pub line: usize,
    pub column: usize,
    /// How many columns the character takes: 1, or 2 for Chinese and emoji.
    pub width: usize,
    pub character: char,
    /// Accents and joiners that belong to the character.
    pub combining: Vec<char>,
    pub style: Style,
    /// `None` where the screen's own background shows.
    pub background: Option<Rgb>,
    pub selected: bool,
    /// It belongs to something the user is searching for.
    pub found: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub foreground: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub strikeout: bool,
    pub underline: Option<Underline>,
    pub underline_color: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub line: usize,
    pub column: usize,
    /// How many columns the character under it takes.
    pub width: usize,
    pub shape: CursorShape,
    pub blinking: bool,
    pub color: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
    /// The program does not want it seen. Input methods still belong where it is.
    Hidden,
}

impl Screen {
    /// What a person reads on it, without the blanks at the end of each line and of the whole.
    pub fn text(&self) -> String {
        let mut lines = vec![(String::new(), 0); self.lines];
        for cell in &self.cells {
            let (line, end) = &mut lines[cell.line];
            line.extend(std::iter::repeat_n(' ', cell.column - *end));
            line.push(cell.character);
            line.extend(&cell.combining);
            *end = cell.column + cell.width;
        }
        let lines: Vec<_> = lines.iter().map(|(line, _)| line.trim_end()).collect();
        lines.join("\n").trim_end().into()
    }

    pub(crate) fn capture(term: &Term<Listener>, palette: &Palette, found: &[Match]) -> Self {
        // The emulator has a way to tell all of this at once, but dies there if half a wide
        // character is under the cursor.
        let grid = term.grid();
        let scrolled = grid.display_offset();
        let selection = term.selection.as_ref();
        let selection = selection.and_then(|selection| selection.to_range(term));
        let color = |color| palette.resolve(color, term.colors());
        let screen_background = color(ansi::Color::Named(NamedColor::Background));

        // Neighbours mostly share their colours.
        let mut checked = None;
        let mut readable = |foreground, background| match checked {
            Some((pair, readable)) if pair == (foreground, background) => readable,
            _ => {
                let readable = palette.readable(foreground, background);
                checked = Some(((foreground, background), readable));
                readable
            }
        };
        // Both are in reading order, so one pass over the matches is enough.
        let mut found = found.iter().peekable();
        let mut cells = Vec::new();
        for indexed in grid.display_iter() {
            let (point, cell) = (indexed.point, indexed.cell);
            let Some(place) = point_to_viewport(scrolled, point) else {
                continue;
            };
            let flags = cell.flags;
            let Some((character, width)) = character(&grid[point.line], point.column.0) else {
                continue;
            };
            let hidden = flags.contains(Flags::HIDDEN);
            let character = if hidden { ' ' } else { character };
            let mut foreground = color(cell.fg);
            let mut background = color(cell.bg);
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut foreground, &mut background);
            }
            // Block characters are parts of pictures, and faint text is meant to be faint.
            let is_text = !matches!(character, ' ' | '\u{2500}'..='\u{259f}');
            if flags.contains(Flags::DIM) {
                foreground = dim(foreground, background);
            } else if is_text && from_palette(cell.fg) && from_palette(cell.bg) {
                foreground = readable(foreground, background);
            }
            let selected = selection.is_some_and(|range| {
                (0..width).any(|part| range.contains(Point::new(point.line, point.column + part)))
            });
            while found.next_if(|found| *found.end() < point).is_some() {}
            let background = (background != screen_background).then_some(background);
            let decorated = flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT) && !hidden;
            if character == ' ' && background.is_none() && !selected && !decorated {
                continue;
            }
            cells.push(Cell {
                line: place.line,
                column: place.column.0,
                width,
                character,
                combining: cell
                    .zerowidth()
                    .filter(|_| !hidden)
                    .unwrap_or_default()
                    .to_vec(),
                style: Style {
                    foreground,
                    bold: flags.contains(Flags::BOLD),
                    italic: flags.contains(Flags::ITALIC),
                    strikeout: flags.contains(Flags::STRIKEOUT) && !hidden,
                    underline: underline(flags).filter(|_| !hidden),
                    underline_color: cell.underline_color().map_or(foreground, color),
                },
                background,
                selected,
                found: found.peek().is_some_and(|found| found.contains(&point)),
            });
        }

        let style = term.cursor_style();
        let shape = match style.shape {
            _ if !term.mode().contains(TermMode::SHOW_CURSOR) => CursorShape::Hidden,
            ansi::CursorShape::Hidden => CursorShape::Hidden,
            ansi::CursorShape::Underline => CursorShape::Underline,
            ansi::CursorShape::Beam => CursorShape::Bar,
            ansi::CursorShape::Block | ansi::CursorShape::HollowBlock => CursorShape::Block,
        };
        let mut point = grid.cursor.point;
        let width = character(&grid[point.line], point.column.0).map(|(_, width)| width);
        if width.is_none() {
            point.column -= 1;
        }
        let place = point_to_viewport(scrolled, point);
        let cursor = place
            .filter(|place| place.line < grid.screen_lines())
            .map(|place| Cursor {
                line: place.line,
                column: place.column.0,
                width: width.unwrap_or(2),
                shape,
                blinking: style.blinking,
                color: color(ansi::Color::Named(NamedColor::Cursor)),
            });

        Self {
            columns: grid.columns(),
            lines: grid.screen_lines(),
            background: screen_background,
            cells,
            cursor,
            mouse: term.mode().intersects(TermMode::MOUSE_MODE),
            scrolled,
            history: grid.history_size(),
        }
    }
}

/// Whether it is one of the colours that the user's theme decides.
fn from_palette(color: ansi::Color) -> bool {
    matches!(color, ansi::Color::Named(_) | ansi::Color::Indexed(..16))
}

fn underline(flags: Flags) -> Option<Underline> {
    [
        (Flags::UNDERLINE, Underline::Single),
        (Flags::DOUBLE_UNDERLINE, Underline::Double),
        (Flags::UNDERCURL, Underline::Curly),
        (Flags::DOTTED_UNDERLINE, Underline::Dotted),
        (Flags::DASHED_UNDERLINE, Underline::Dashed),
    ]
    .into_iter()
    .find_map(|(flag, underline)| flags.contains(flag).then_some(underline))
}

/// The character that a cell shows, and over how many columns. The second cell of a wide one has
/// none, and a wide one is blank if a program has overwritten its other half.
pub(crate) fn character(row: &Row<cell::Cell>, column: usize) -> Option<(char, usize)> {
    let is = |column, flag| column < row.len() && row[Column(column)].flags.contains(flag);
    let is_whole = |column| is(column, Flags::WIDE_CHAR) && is(column + 1, Flags::WIDE_CHAR_SPACER);
    match row[Column(column)].c {
        _ if column > 0 && is_whole(column - 1) => None,
        it if is_whole(column) => Some((it, 2)),
        _ if is(column, Flags::WIDE_CHAR) => Some((' ', 1)),
        // It moves the cursor and shows nothing.
        '\t' => Some((' ', 1)),
        it => Some((it, 1)),
    }
}
