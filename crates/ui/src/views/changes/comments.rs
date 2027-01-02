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
use mia_domain::review_notes::{Comment, Line};

use super::{files, notes, review::Review};
use crate::{
    ActiveLanguage as _, ActivePalette as _, Icon, Surfaces as _, TextSize as _, button, hint,
    icon_button, main_button, pt, spoken,
};

fn line(side: DiffSide, number: usize) -> Line {
    let is_old = side == DiffSide::Original;
    Line { is_old, number }
}

/// Where a line stands in the file with this `path`.
fn place(line: Line, path: &SharedString) -> DiffLinePosition {
    let side = match line.is_old {
        true => DiffSide::Original,
        false => DiffSide::Modified,
    };
    DiffLinePosition::new(path.clone(), side, line.number)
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
            from: line(lines.side(), lines.start()),
            to: line(lines.end_side(), lines.end()),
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
        if let Some(place) = self.lines.nearest_line(|path| place(comment.to, path), cx) {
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
        let text = writing.field.read(cx).value();
        self.notes.write(writing.comment, &text);
        notes::keep(&self.notes, self.session, &self.desk, cx);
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
        notes::keep(&self.notes, self.session, &self.desk, cx);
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
            let place = self
                .lines
                .nearest_line(|path| place(comment.to, path), cx)?;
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
