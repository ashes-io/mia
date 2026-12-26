//! What the user has to say about single lines. It waits until it goes to the worker, or to its
//! bot, as one message.

use gpui_kit::{
    component::{
        StyledExt as _,
        diff::{DiffAnnotation, DiffLinePosition, DiffLineRange, DiffSide},
        input::{Escape, InputEvent, Textarea, TextareaState},
    },
    prelude::*,
    *,
};
use serde::{Deserialize, Serialize};

use super::{files, review::Review};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Language, Surfaces as _, TextSize as _, button,
    hint, icon_button, main_button, pt, spoken,
};

/// So many lines are repeated in a message at most. The rest is where the message says.
const QUOTED: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// What the file is called in the tree.
    pub(super) file: String,
    /// Where it is, for whoever reads the message.
    path: String,
    from: Line,
    to: Line,
    /// The lines as they were, which tell what is meant after they have changed.
    lines: String,
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Line {
    /// It is one of those that are gone.
    is_old: bool,
    number: usize,
}

impl Line {
    fn new(side: DiffSide, number: usize) -> Self {
        let is_old = side == DiffSide::Original;
        Self { is_old, number }
    }

    fn at(self, path: &SharedString) -> DiffLinePosition {
        let side = match self.is_old {
            true => DiffSide::Original,
            false => DiffSide::Modified,
        };
        DiffLinePosition::new(path.clone(), side, self.number)
    }
}

/// A comment the user is just writing.
pub struct Writing {
    /// It still has its old text, or none if it is not there yet.
    comment: Comment,
    field: Entity<TextareaState>,
    _keys: Subscription,
}

impl Writing {
    fn is_new(&self) -> bool {
        self.comment.text.is_empty()
    }
}

impl Review {
    /// Has the user write about these lines.
    pub(super) fn comment_on(
        &mut self,
        lines: &DiffLineRange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = self.lines.file() else {
            return;
        };
        let comment = Comment {
            file: files::id(file).into(),
            path: file.path.to_string_lossy().into_owned(),
            from: Line::new(lines.side(), lines.start()),
            to: Line::new(lines.end_side(), lines.end()),
            lines: self.lines.text_of(lines),
            text: String::new(),
        };
        self.write(comment, window, cx);
    }

    /// Has the user write about the lines they have selected, or else about the change they are at.
    pub(super) fn comment_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(lines) = self.lines.selected_or_current(cx) {
            self.comment_on(&lines, window, cx);
        }
    }

    fn write(&mut self, comment: Comment, window: &mut Window, cx: &mut Context<Self>) {
        // What the user has begun elsewhere is kept.
        let begun = self.writing.as_ref();
        if begun.is_some_and(|it| !it.field.read(cx).value().trim().is_empty()) {
            self.finish_comment(window, cx);
        }
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 10)
                .submit_on_enter(true)
                .default_value(comment.text.clone())
        });
        hint(&field, |l| l.what_should_be_different(), window, cx);
        let keys = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.finish_comment(window, cx);
            }
        });
        if let Some(place) = self.lines.nearest_line(|path| comment.to.at(path), cx) {
            self.lines.reveal_annotation(&place, cx);
        }
        field.update(cx, |field, cx| field.focus(window, cx));
        self.writing = Some(Writing {
            comment,
            field,
            _keys: keys,
        });
        cx.notify();
    }

    /// Takes the comment as it is written. Without a word it is none.
    fn finish_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        let comments = &mut self.notes.comments;
        // The one that is changed can have been sent meanwhile.
        let nth = comments.iter().position(|it| *it == writing.comment);
        let comment = Comment {
            text: writing.field.read(cx).value().trim().to_owned(),
            ..writing.comment
        };
        match (nth, comment.text.is_empty()) {
            (None, true) => {}
            (None, false) => comments.push(comment),
            (Some(nth), true) => drop(comments.remove(nth)),
            (Some(nth), false) => comments[nth] = comment,
        }
        self.notes.keep(self.session, &self.desk, cx);
        self.list(cx);
        self.leave_comment(window, cx);
    }

    /// Goes back to the lines. What is not taken yet is gone.
    pub(super) fn leave_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.writing = None;
        window.focus(&self.lines.focus_handle(cx), cx);
        cx.notify();
    }

    fn delete_comment(&mut self, comment: &Comment, cx: &mut Context<Self>) {
        self.notes.comments.retain(|it| it != comment);
        self.notes.keep(self.session, &self.desk, cx);
        self.list(cx);
        cx.notify();
    }

    /// Where the comments on the open file stand.
    pub(super) fn annotations(&self, cx: &App) -> Vec<DiffAnnotation> {
        let Some(file) = self.lines.file().map(files::id) else {
            return Vec::new();
        };
        let writing = self.writing.as_ref().map(|writing| &writing.comment);
        let comments = self.notes.comments.iter().enumerate();
        let comments = comments
            .filter(|(_, comment)| Some(*comment) != writing)
            .map(|(nth, comment)| (ElementId::from(("comment", nth)), comment));
        let writing = writing.map(|comment| (ElementId::from("writing"), comment));
        let here = comments
            .chain(writing)
            .filter(|(_, comment)| comment.file == file.as_ref());
        here.filter_map(|(id, comment)| {
            let place = self.lines.nearest_line(|path| comment.to.at(path), cx)?;
            Some(DiffAnnotation::line(id, place))
        })
        .collect()
    }

    /// Draws one of them.
    pub(super) fn annotation(&self, id: &ElementId, cx: &mut Context<Self>) -> AnyElement {
        let ElementId::NamedInteger(_, nth) = id else {
            return self.comment_field(cx).into_any_element();
        };
        let nth = *nth as usize;
        let Some(comment) = self.notes.comments.get(nth) else {
            return div().into_any_element();
        };
        let (changed, deleted) = (comment.clone(), comment.clone());
        let l = cx.language();
        let text = spoken(comment.text.clone())
            .list()
            .text_color(cx.palette().ink);
        beside_lines(cx)
            .id(("comment", nth))
            .role(Role::Group)
            .aria_label(l.comment_on_a_line())
            .test_support()
            .flex()
            .items_start()
            .gap(pt(4.))
            .child(div().flex_1().min_w_0().py(pt(4.)).child(text))
            .child(icon_button("change", Icon::Edit, l.change_this()).on_click(
                cx.listener(move |this, _, window, cx| this.write(changed.clone(), window, cx)),
            ))
            .child(
                icon_button("delete", Icon::Remove, l.delete_the_comment())
                    .on_click(cx.listener(move |this, _, _, cx| this.delete_comment(&deleted, cx))),
            )
            .into_any_element()
    }

    fn comment_field(&self, cx: &mut Context<Self>) -> Div {
        let l = cx.language();
        let Some(writing) = &self.writing else {
            return div();
        };
        let field = Textarea::new(&writing.field)
            .aria_label(l.comment_on_a_line())
            .bg(cx.palette().card)
            .list();
        let done = match writing.is_new() {
            true => l.add_comment(),
            false => l.save(),
        };
        let buttons = div()
            .h_flex()
            .justify_end()
            .gap(pt(8.))
            .child(
                button("cancel", l.cancel())
                    .on_click(cx.listener(|this, _, window, cx| this.leave_comment(window, cx))),
            )
            .child(
                main_button("comment", done)
                    .on_click(cx.listener(|this, _, window, cx| this.finish_comment(window, cx))),
            );
        beside_lines(cx)
            .v_flex()
            .gap(pt(8.))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.leave_comment(window, cx)))
            .child(field)
            .child(buttons)
    }
}

/// Stands out from the lines above and below it.
fn beside_lines(cx: &App) -> Div {
    div()
        .card(cx)
        .m(pt(8.))
        .max_w(pt(640.))
        .pl(pt(10.))
        .pr(pt(6.))
        .py(pt(6.))
        .font_family(crate::SANS)
}

/// All comments in one message, which can be understood without mia's window.
pub fn message(comments: &[Comment], l: Language) -> String {
    let mut message = String::from(l.please_see_to_these());
    for comment in comments {
        message += "\n\n";
        message += &describe_comment(comment, l);
    }
    message
}

/// Each comment paired with the file it is on, so that a mission can hand each file back to
/// whoever built that part.
pub fn notes(comments: &[Comment], l: Language) -> Vec<mia_domain::FileNote> {
    comments
        .iter()
        .map(|comment| mia_domain::FileNote {
            file: comment.path.clone().into(),
            text: describe_comment(comment, l),
        })
        .collect()
}

fn describe_comment(comment: &Comment, l: Language) -> String {
    let mut out = l.place(comment);
    out += "\n\n";
    for line in comment.lines.lines().take(QUOTED) {
        out += &format!("> {line}\n");
    }
    if comment.lines.lines().count() > QUOTED {
        out += "> …\n";
    }
    out += "\n";
    out += &comment.text;
    out
}

impl Language {
    /// Where the lines of a comment are.
    fn place(self, comment: &Comment) -> String {
        let Comment { path, from, to, .. } = comment;
        let line = |line: Line| match (line.is_old, line.number.to_string()) {
            (true, number) => self.line_before_the_change(&number),
            (false, number) => self.line_of_a_file(&number),
        };
        match from == to {
            true => self.place_of_a_comment(&line(*from), path),
            false => self.place_of_a_long_comment(&line(*from), path, &line(*to)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Comment, Line, message};
    use crate::Language;

    #[test]
    fn a_message_names_the_place_and_repeats_the_lines_of_each_comment() {
        let line = |is_old, number| Line { is_old, number };
        let comment = |from, to, lines: &str, text: &str| Comment {
            file: "\"a.rs\"".into(),
            path: "a.rs".into(),
            from,
            to,
            lines: lines.into(),
            text: text.into(),
        };
        let long = "x\n".repeat(13);
        let comments = [
            comment(line(false, 3), line(false, 3), "let a = 1;\n", "Why 1?"),
            comment(line(true, 4), line(false, 17), &long, "Shorter, please."),
        ];
        let expected = format!(
            "I have looked at your changes. Please see to this:\n\n\
             `a.rs`, line 3:\n\n> let a = 1;\n\nWhy 1?\n\n\
             `a.rs`, from line 4 (before the change) to line 17:\n\n{}> …\n\nShorter, please.",
            "> x\n".repeat(12)
        );
        assert_eq!(message(&comments, Language::EN), expected);
    }
}
