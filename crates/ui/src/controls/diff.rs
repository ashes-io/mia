use gpui_kit::{base::SelectableText, component::StyledExt as _, prelude::*, *};
use mia_domain::{ChangeKind, FileChange, Line};

use crate::{ActiveLanguage as _, ActivePalette as _, Language, Palette, TextSize as _, pt};

/// What was done to files, or would be, line by line, each below its name. Of more than `limit`
/// lines only the first are shown. Whoever shows it gives it a ground.
pub fn diff(changes: &[FileChange], limit: usize, cx: &App) -> Div {
    let mut left = limit;
    let files = changes.iter().enumerate().map(|(nth, change)| {
        let lines = changed_lines(change, left, cx);
        left = left.saturating_sub(count(change));
        file(nth, change, lines, cx)
    });
    div().v_flex().w_full().gap(pt(6.)).children(files)
}

/// How many lines there are to show.
fn count(change: &FileChange) -> usize {
    change.hunks.iter().map(|hunk| hunk.lines.len()).sum()
}

/// How many lines were added and removed.
pub fn count_lines(changes: &[FileChange]) -> (usize, usize) {
    let lines = changes
        .iter()
        .flat_map(|change| &change.hunks)
        .flat_map(|hunk| &hunk.lines);
    lines.fold((0, 0), |(added, removed), line| match line {
        Line::Added(_) => (added + 1, removed),
        Line::Removed(_) => (added, removed + 1),
        Line::Same(_) => (added, removed),
    })
}

/// How many lines were added and removed, in as little room as possible.
pub fn line_counts((added, removed): (usize, usize), cx: &App) -> Div {
    let p = cx.palette();
    let count = |sign: &str, count: usize, color| {
        (count > 0).then(|| div().text_color(color).child(format!("{sign}{count}")))
    };
    div()
        .h_flex()
        .flex_none()
        .gap(pt(6.))
        .second()
        .tabular()
        .children(count("+", added, p.green.text))
        .children(count("−", removed, p.red.text))
}

/// The changes of one file, whose name stands above them. `None` if nothing in it can be shown line
/// by line.
pub fn changed_lines(change: &FileChange, limit: usize, cx: &App) -> Option<Div> {
    let p = cx.palette();
    let mut left = limit;
    let shown = change.hunks.iter().map_while(|hunk| {
        let shown = &hunk.lines[..hunk.lines.len().min(left)];
        left -= shown.len();
        (!shown.is_empty()).then_some((hunk, shown))
    });
    let hunks = shown.enumerate().map(|(nth, (hunk, lines))| {
        let (mut before, mut after) = hunk.start.unzip();
        let rows = lines.iter().enumerate();
        let rows = rows.map(|(nth, line)| row(nth, line, &mut before, &mut after, p));
        div()
            .id(("hunk", nth))
            .v_flex()
            .when(nth > 0, |hunk| {
                hunk.mt(pt(6.)).pt(pt(6.)).border_t_1().border_color(p.line)
            })
            .children(rows)
    });
    let hunks: Vec<_> = hunks.collect();
    (!hunks.is_empty()).then(|| div().v_flex().w_full().code().children(hunks))
}

/// One line with its number, which goes on from `before` or `after`.
fn row(
    nth: usize,
    line: &Line,
    before: &mut Option<u32>,
    after: &mut Option<u32>,
    p: &Palette,
) -> impl IntoElement + use<> {
    let next = |number: &mut Option<u32>| {
        let this = *number;
        *number = this.map(|number| number + 1);
        this
    };
    let (sign, text, number, ground, color) = match line {
        Line::Same(text) => {
            next(before);
            (" ", text, next(after), None, p.faint)
        }
        Line::Added(text) => ("+", text, next(after), Some(p.added_line), p.green.text),
        Line::Removed(text) => ("−", text, next(before), Some(p.removed_line), p.red.text),
    };
    div()
        .id(nth)
        .role(Role::Label)
        .aria_label(format!("{sign} {text}"))
        .test_support()
        .flex()
        .w_full()
        .children(number.map(|number| {
            let number = div().child(number.to_string()).text_color(p.faint);
            number.flex_none().w(pt(34.)).text_right().tabular()
        }))
        .child(
            div()
                .flex_none()
                .w(pt(24.))
                .text_center()
                .text_color(color)
                .child(sign),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pr(pt(12.))
                .child(SelectableText::new("text", text.clone()).in_paint_order()),
        )
        .when_some(ground, |row, color| row.bg(color))
}

fn file(nth: usize, change: &FileChange, lines: Option<Div>, cx: &App) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let what = l.change(&change.kind);
    let counts = count_lines(std::slice::from_ref(change));
    let (added, removed) = counts;
    let name = SharedString::from(change.path.clone());
    div()
        .id(("file", nth))
        .role(Role::Group)
        .aria_label(l.changed_file(&change.path, what.as_deref(), added, removed))
        .test_support()
        .v_flex()
        .w_full()
        .child(
            div()
                .h_flex()
                .gap(pt(8.))
                .px(pt(12.))
                .py(pt(4.))
                .child(div().min_w_0().code().truncate().child(name))
                .children(
                    what.map(|what| div().flex_none().label().text_color(p.faint).child(what)),
                )
                .child(div().flex_1())
                .child(line_counts(counts, cx)),
        )
        .children(lines)
}

impl Language {
    /// What happened to a file apart from an ordinary change.
    pub(crate) fn change(self, kind: &ChangeKind) -> Option<SharedString> {
        Some(match kind {
            ChangeKind::Edited => return None,
            ChangeKind::Created => self.file_is_new().into(),
            ChangeKind::Deleted => self.file_is_deleted().into(),
            ChangeKind::Moved { from } => self.file_is_moved(from).into(),
        })
    }

    pub(crate) fn changed_file(
        self,
        path: &str,
        what: Option<&str>,
        added: usize,
        removed: usize,
    ) -> String {
        match what {
            None => self.lines_of_file(added, path, removed),
            Some(what) => self.lines_of_file_and_more(added, path, removed, what),
        }
    }
}
