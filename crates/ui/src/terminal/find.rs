//! Finds text in a terminal's output.

use gpui_kit::{
    AppContext as _, Context, Entity, SharedString, Subscription, Window, prelude::*, *,
};
use mia_terminal::{Cell, Direction};

use super::{FindText, TerminalPane};
use crate::{ActiveLanguage as _, Find, FindBar};

pub(super) struct Finding {
    bar: Entity<FindBar>,
    needle: SharedString,
    _wishes: Subscription,
}

impl TerminalPane {
    pub(crate) fn open_find(&mut self, _: &FindText, window: &mut Window, cx: &mut Context<Self>) {
        let finding = self.finding.get_or_insert_with(|| {
            let bar = cx.new(|cx| FindBar::new(window, cx));
            let wishes = cx.subscribe_in(
                &bar,
                window,
                |pane, _, wish: &Find, window, cx| match wish {
                    Find::Text(text) => {
                        if let Some(finding) = &mut pane.finding {
                            finding.needle = text.clone();
                        }
                        pane.terminal.search(text);
                        pane.find(Direction::Up, cx);
                    }
                    Find::Earlier => pane.find(Direction::Up, cx),
                    Find::Later => pane.find(Direction::Down, cx),
                    Find::Close => pane.close_find(window, cx),
                },
            );
            Finding {
                bar,
                needle: SharedString::default(),
                _wishes: wishes,
            }
        });
        let bar = finding.bar.clone();
        bar.update(cx, |bar, cx| bar.focus(window, cx));
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finding = None;
        self.terminal.search("");
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn find(&mut self, direction: Direction, cx: &mut Context<Self>) {
        let needle_len = self
            .finding
            .as_ref()
            .map(|it| it.needle.chars().count())
            .unwrap_or(0);
        let found = if needle_len == 0 || !self.terminal.find(direction) {
            None
        } else {
            let screen = self.terminal.screen();
            let (nth, count) = count_matches(&screen.cells, screen.columns, needle_len);
            let is_whole = screen.history == 0;
            Some(cx.language().found(nth.max(1), count.max(1), is_whole))
        };
        if let Some(finding) = &self.finding {
            finding.bar.update(cx, |bar, cx| bar.found(found, cx));
        }
        cx.notify();
    }

    pub(super) fn find_bar(&self) -> Option<impl IntoElement + use<>> {
        let bar = self.finding.as_ref()?.bar.clone();
        Some(div().absolute().top(px(8.)).right(px(14.)).child(bar))
    }
}

/// Counts the matches in view from top to bottom, and which one is selected.
fn count_matches(cells: &[Cell], columns: usize, needle_len: usize) -> (usize, usize) {
    let mut count = 0usize;
    let mut selected = 0usize;
    let mut run_chars = 0usize;
    let mut prev: Option<(usize, usize)> = None;
    for cell in cells.iter().filter(|cell| cell.found) {
        let continues = prev.is_some_and(|(line, end_col)| {
            (cell.line == line && cell.column == end_col)
                || (cell.line == line + 1 && end_col >= columns && cell.column == 0)
        }) && run_chars < needle_len;
        if continues {
            run_chars += 1;
        } else {
            count += 1;
            run_chars = 1;
        }
        if cell.selected {
            selected = count;
        }
        prev = Some((cell.line, cell.column + cell.width));
    }
    (selected, count)
}
