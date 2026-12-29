use std::sync::LazyLock;

use alacritty_terminal::{
    Term,
    grid::{self, Dimensions as _},
    index::{self, Boundary, Column, Point, Side},
    selection::{Selection, SelectionType},
    term::{
        TermMode, point_to_viewport,
        search::{Match, RegexIter, RegexSearch},
        viewport_to_point,
    },
};
#[cfg(unix)]
use rustix::termios::{Winsize, tcsetwinsize};

use crate::{
    events::Event,
    input::{MouseAction, Position},
    keys::{Key, KeyPress, Modifiers},
    palette::Palette,
    relay::Act,
    screen::Screen,
    terminal::{Listener, Program, Size, Terminal, lock},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    /// Towards older output if positive.
    Lines(i32),
    /// Towards older output if positive.
    Pages(i32),
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionKind {
    Cells,
    Words,
    Lines,
}

/// Which half of a cell is pointed at. A selection starts and ends at the nearer edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// A link on the screen. The program chose the address, so it is untrusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub uri: String,
    /// The cells in view that belong to it.
    pub cells: Vec<Position>,
}

/// How far above and below the view a match may begin or end.
const SEARCH_MARGIN: usize = 100;

/// How the user looks at the screen. This belongs to the terminal, so a view that is closed and
/// opened again shows the same.
impl Terminal {
    pub fn screen(&self) -> Screen {
        let palette = *lock(&self.shared.palette);
        let mut search = lock(&self.shared.search);
        let term = self.shared.term.lock();
        let found = search.as_mut().map(|search| matches_in_view(&term, search));
        let mut screen = Screen::capture(&term, &palette, &found.unwrap_or_default());
        screen.mouse &= self.exit().is_none();
        screen
    }

    pub fn size(&self) -> Size {
        *lock(&self.shared.size)
    }

    /// Changes the size of the terminal and tells the program. If that runs in another process,
    /// the size changes once that has done so.
    pub fn resize(&self, size: Size) {
        let size = size.at_least_one_character();
        match &self.shared.program {
            #[cfg(unix)]
            Program::Here { pty, .. } if size != self.size() => {
                let mut reader = lock(&self.shared.reader);
                self.shared.resize(&mut reader, size);
                // Fails only once the program has ended.
                let _ = tcsetwinsize(
                    pty,
                    Winsize {
                        ws_row: size.lines,
                        ws_col: size.columns,
                        ws_xpixel: size.columns.saturating_mul(size.cell_width),
                        ws_ypixel: size.lines.saturating_mul(size.cell_height),
                    },
                );
            }
            #[cfg(windows)]
            Program::Here { requests } if size != self.size() => {
                let mut reader = lock(&self.shared.reader);
                self.shared.resize(&mut reader, size);
                requests.send(crate::pump::Request::Resize(size.window_size()));
            }
            Program::Here { .. } => {}
            // Others may look at it in another size, so asking again and again would never end.
            Program::Elsewhere { act, wanted } => {
                if lock(wanted).replace(size) != Some(size) {
                    act(Act::Resize(size));
                }
            }
        }
    }

    pub fn set_palette(&self, palette: Palette) {
        *lock(&self.shared.palette) = palette;
        self.shared.followers.tell(Event::Screen);
        self.shared
            .program
            .is_elsewhere(|| Act::SetPalette(palette));
    }

    pub fn scroll(&self, scroll: Scroll) {
        let mut term = self.shared.term.lock();
        let page = term.screen_lines() as i32;
        term.scroll_display(match scroll {
            Scroll::Lines(lines) => grid::Scroll::Delta(lines),
            Scroll::Pages(pages) => grid::Scroll::Delta(pages.saturating_mul(page)),
            Scroll::Top => grid::Scroll::Top,
            Scroll::Bottom => grid::Scroll::Bottom,
        });
    }

    /// Turns the wheel by `lines` at a cell, up if positive. It scrolls the view, unless the
    /// program wants the mouse or fills the screen itself.
    pub fn wheel(&self, lines: i32, at: Position, modifiers: Modifiers) {
        let mode = self.shared.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift {
            let notches = lock(&self.shared.input).turn_wheel(lines);
            let action = if notches > 0 {
                MouseAction::WheelUp
            } else {
                MouseAction::WheelDown
            };
            for _ in 0..notches.unsigned_abs() {
                self.mouse(action, at, modifiers);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let key = KeyPress::from(if lines > 0 { Key::Up } else { Key::Down });
            for _ in 0..lines.unsigned_abs() {
                self.press(&key);
            }
        } else {
            self.scroll(Scroll::Lines(lines));
        }
    }

    /// Starts a new selection at a cell. Cells are only selected once it is extended.
    pub fn select(&self, kind: SelectionKind, at: Position, half: Half) {
        let kind = match kind {
            SelectionKind::Cells => SelectionType::Simple,
            SelectionKind::Words => SelectionType::Semantic,
            SelectionKind::Lines => SelectionType::Lines,
        };
        let mut term = self.shared.term.lock();
        term.selection = Some(Selection::new(kind, point(&term, at), half.into()));
    }

    pub fn extend_selection(&self, at: Position, half: Half) {
        let mut term = self.shared.term.lock();
        let point = point(&term, at);
        if let Some(selection) = &mut term.selection {
            selection.update(point, half.into());
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        self.shared
            .term
            .lock()
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }

    /// Marks every place that contains `text`, in any case unless it has capitals.
    /// An empty text ends the search.
    pub fn search(&self, text: &str) {
        let mut pattern = String::new();
        for character in text.chars() {
            if r"\.+*?()|[]{}^$#&-~".contains(character) {
                pattern.push('\\');
            }
            pattern.push(character);
        }
        // An error means that the text is far too long to be found on a screen.
        let search = (!text.is_empty())
            .then(|| RegexSearch::new(&pattern).ok())
            .flatten();
        *lock(&self.shared.search) = search;
        self.shared.term.lock().selection = None;
    }

    /// Selects the next match in a direction and brings it into view, going round at the ends.
    /// Returns `false` if there is none.
    pub fn find(&self, direction: Direction) -> bool {
        let mut search = lock(&self.shared.search);
        let Some(search) = search.as_mut() else {
            return false;
        };
        let mut term = self.shared.term.lock();
        let current = term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&term));
        let current = current.map(|range| range.start);
        let last = Position {
            line: term.screen_lines(),
            column: term.columns(),
        };
        let (origin, towards) = match direction {
            Direction::Up => (
                current.map_or(point(&term, last), |start| {
                    start.sub(&*term, Boundary::None, 1)
                }),
                index::Direction::Left,
            ),
            Direction::Down => (
                current.map_or(point(&term, Position { line: 0, column: 0 }), |start| {
                    start.add(&*term, Boundary::None, 1)
                }),
                index::Direction::Right,
            ),
        };
        let Some(found) = term.search_next(search, origin, towards, Side::Left, None) else {
            return false;
        };
        let mut selection = Selection::new(SelectionType::Simple, *found.start(), Side::Left);
        selection.update(*found.end(), Side::Right);
        term.selection = Some(selection);
        term.scroll_to_point(*found.start());
        true
    }

    /// The link at a cell: one the program declared, or a web address in its text.
    pub fn link_at(&self, at: Position) -> Option<Link> {
        let term = self.shared.term.lock();
        if at.line >= term.screen_lines() || at.column >= term.columns() {
            return None;
        }
        let point = point(&term, at);
        let scrolled = term.grid().display_offset();
        let place = |point| {
            let place = point_to_viewport(scrolled, point)?;
            let position = Position {
                line: place.line,
                column: place.column.0,
            };
            (position.line < term.screen_lines()).then_some(position)
        };
        if let Some(link) = term.grid()[point].hyperlink() {
            let cells = term.grid().display_iter();
            let cells = cells.filter(|cell| cell.hyperlink().as_ref() == Some(&link));
            let cells = cells.filter_map(|cell| place(cell.point)).collect();
            return Some(Link {
                uri: link.uri().to_owned(),
                cells,
            });
        }

        let mut address = ADDRESS.clone();
        let (start, end) = (term.line_search_left(point), term.line_search_right(point));
        let found = RegexIter::new(start, end, index::Direction::Right, &term, &mut address)
            .find(|found| found.contains(&point))?;
        let (start, mut end) = found.into_inner();
        let mut uri = term.bounds_to_string(start, end);
        while uri.ends_with(['.', ',', ';', ':', '!', '?', '\'', '*', '_', '~'])
            || uri.ends_with(')') && uri.matches(')').count() > uri.matches('(').count()
            || uri.ends_with(']') && uri.matches(']').count() > uri.matches('[').count()
        {
            // It ends the sentence around the address.
            uri.pop();
            end = end.sub(&*term, Boundary::None, 1);
        }
        let cells = term.grid().iter_from(start.sub(&*term, Boundary::None, 1));
        let cells = cells
            .map(|cell| cell.point)
            .take_while(|point| *point <= end);
        (point <= end).then(|| Link {
            uri,
            cells: cells.filter_map(place).collect(),
        })
    }
}

/// Web and mail addresses, up to what cannot be part of one: spaces, quotes, the frames that
/// programs draw, and Chinese punctuation.
static ADDRESS: LazyLock<RegexSearch> = LazyLock::new(|| {
    let address = concat!(
        r"(https?://|file://|mailto:)",
        r#"[^\s"'<>`{}|\\^\u{0}-\u{1f}\u{7f}-\u{9f}‘’“”"#,
        r"\u{2500}-\u{259f}\u{3000}-\u{303f}\u{ff00}-\u{ffef}]+",
    );
    RegexSearch::new(address).expect("a valid pattern")
});

impl From<Half> for Side {
    fn from(half: Half) -> Self {
        match half {
            Half::Left => Self::Left,
            Half::Right => Self::Right,
        }
    }
}

/// The cell in the whole output for a cell in view.
fn point(term: &Term<Listener>, at: Position) -> Point {
    let line = at.line.min(term.screen_lines() - 1);
    let column = Column(at.column.min(term.columns() - 1));
    viewport_to_point(term.grid().display_offset(), Point::new(line, column))
}

fn matches_in_view(term: &Term<Listener>, search: &mut RegexSearch) -> Vec<Match> {
    let last = Position {
        line: term.screen_lines(),
        column: term.columns(),
    };
    let (top, bottom) = (
        point(term, Position { line: 0, column: 0 }),
        point(term, last),
    );
    let mut start = term.line_search_left(top);
    start.line = start
        .line
        .max(top.line - SEARCH_MARGIN)
        .max(term.topmost_line());
    let mut end = term.line_search_right(bottom);
    end.line = end
        .line
        .min(bottom.line + SEARCH_MARGIN)
        .min(term.bottommost_line());
    RegexIter::new(start, end, index::Direction::Right, term, search).collect()
}
