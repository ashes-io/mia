use gpui_kit::{base::SelectableText, component::StyledExt as _, prelude::*, *};
use mia_domain::{ChangeKind, FileChange, Hunk, Line};

use crate::{ActiveLanguage as _, ActivePalette as _, Language, TextSize as _};

/// What was done to files, or would be, line by line. Of more than `limit` lines only the first
/// are shown.
pub fn diff(changes: &[FileChange], limit: usize, cx: &App) -> Div {
    let mut left = limit;
    let files = changes.iter().enumerate().map(|(nth, change)| {
        let hunks: Vec<_> = (change.hunks.iter())
            .map_while(|hunk| {
                let shown = &hunk.lines[..hunk.lines.len().min(left)];
                left -= shown.len();
                (!shown.is_empty()).then_some((hunk, shown))
            })
            .collect();
        file(nth, change, &hunks, cx)
    });
    div().v_flex().w_full().gap(px(8.)).children(files)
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
pub fn line_counts(changes: &[FileChange], cx: &App) -> Div {
    let p = cx.palette();
    let (added, removed) = count_lines(changes);
    let count = |sign: &str, count: usize, color| {
        (count > 0).then(|| div().text_color(color).child(format!("{sign}{count}")))
    };
    div()
        .h_flex()
        .flex_none()
        .gap(px(6.))
        .label()
        .children(count("+", added, p.added))
        .children(count("−", removed, p.removed))
}

fn file(
    nth: usize,
    change: &FileChange,
    hunks: &[(&Hunk, &[Line])],
    cx: &App,
) -> impl IntoElement + use<> {
    let l = cx.language();
    let p = cx.palette();
    let what = l.change(&change.kind);
    let (added, removed) = count_lines(std::slice::from_ref(change));
    let hunks = hunks.iter().enumerate().map(|(nth, (hunk, lines))| {
        let (mut before, mut after) = hunk.start.unzip();
        let next = |number: &mut Option<u32>| {
            let this = *number;
            *number = this.map(|number| number + 1);
            this
        };
        let rows = lines.iter().enumerate().map(|(nth, line)| {
            let (sign, text, number, background) = match line {
                Line::Same(text) => {
                    next(&mut before);
                    (" ", text, next(&mut after), None)
                }
                Line::Added(text) => ("+", text, next(&mut after), Some(p.added_tint)),
                Line::Removed(text) => ("−", text, next(&mut before), Some(p.removed_tint)),
            };
            let color = match line {
                Line::Same(_) => p.faint,
                Line::Added(_) => p.added,
                Line::Removed(_) => p.removed,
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
                    number.flex_none().w(px(36.)).text_right()
                }))
                .child(
                    div()
                        .flex_none()
                        .w(px(22.))
                        .text_center()
                        .text_color(color)
                        .child(sign),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pr(px(10.))
                        .child(SelectableText::new("text", text.clone()).in_paint_order()),
                )
                .when_some(background, |row, color| row.bg(color))
        });
        div()
            .id(("hunk", nth))
            .v_flex()
            .when(nth > 0, |hunk| {
                hunk.mt(px(6.)).pt(px(6.)).border_t_1().border_color(p.line)
            })
            .children(rows)
    });
    let has_lines = hunks.len() > 0;
    div()
        .id(("file", nth))
        .role(Role::Group)
        .aria_label(l.changed_file(&change.path, what.as_deref(), added, removed))
        .test_support()
        .v_flex()
        .w_full()
        .overflow_hidden()
        .rounded(px(8.))
        .border_1()
        .border_color(p.line)
        .bg(p.raised)
        .child(
            div()
                .h_flex()
                .gap(px(8.))
                .px(px(10.))
                .py(px(5.))
                .bg(p.canvas.alpha(0.5))
                .child(
                    div()
                        .min_w_0()
                        .code()
                        .truncate()
                        .child(SharedString::from(change.path.clone())),
                )
                .children(
                    what.map(|what| div().flex_none().label().text_color(p.faint).child(what)),
                )
                .child(div().flex_1())
                .child(line_counts(std::slice::from_ref(change), cx)),
        )
        .when(has_lines, |file| {
            file.child(div().v_flex().py(px(6.)).code().children(hunks))
        })
}

impl Language {
    /// What happened to a file apart from an ordinary change.
    fn change(self, kind: &ChangeKind) -> Option<SharedString> {
        let word = match kind {
            ChangeKind::Edited => return None,
            ChangeKind::Created => self.pick("new", "新建"),
            ChangeKind::Deleted => self.pick("deleted", "删除"),
            ChangeKind::Moved { from } => {
                return Some(match self {
                    Self::English => format!("moved from {from}").into(),
                    Self::Chinese => format!("从 {from} 移来").into(),
                });
            }
        };
        Some(word.into())
    }

    fn changed_file(self, path: &str, what: Option<&str>, added: usize, removed: usize) -> String {
        let what = what.map(|what| format!(", {what}")).unwrap_or_default();
        match self {
            Self::English => format!("{path}{what}, {added} added, {removed} removed"),
            Self::Chinese => format!("{path}{what}, 加 {added} 行，减 {removed} 行"),
        }
    }
}
